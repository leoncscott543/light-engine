//! Strict mutual TLS transport for explicitly named Light peers.

use std::io;
use std::path::{Path, PathBuf};

use crate::wire::{endpoint_config, error};

/// PEM paths for the application CA and this peer's certificate and key.
pub struct TlsCredentials {
    pub ca_certificate: PathBuf,
    pub certificate: PathBuf,
    pub private_key: PathBuf,
}

pub(crate) fn tls_config(
    endpoint: &str,
    host: bool,
    credentials: &TlsCredentials,
) -> io::Result<zenoh::Config> {
    let mut config = endpoint_config("tls", endpoint, host)?;
    let identity = if host { "listen" } else { "connect" };
    for (name, path) in [
        (
            "root_ca_certificate".to_string(),
            &credentials.ca_certificate,
        ),
        (format!("{identity}_certificate"), &credentials.certificate),
        (format!("{identity}_private_key"), &credentials.private_key),
    ] {
        let value = certificate_path(path)?;
        config
            .insert_json5(&format!("transport/link/tls/{name}"), &value)
            .map_err(error)?;
    }
    for field in [
        "enable_mtls",
        "verify_name_on_connect",
        "close_link_on_expiration",
    ] {
        config
            .insert_json5(&format!("transport/link/tls/{field}"), "true")
            .map_err(error)?;
    }
    Ok(config)
}

fn certificate_path(path: &Path) -> io::Result<String> {
    let path = path.canonicalize()?;
    if !path.is_file() {
        return Err(invalid(
            "TLS credential paths must point to regular PEM files",
        ));
    }
    let path = path
        .to_str()
        .ok_or_else(|| invalid("TLS credential paths must be valid UTF-8"))?;
    serde_json::to_string(path).map_err(error)
}

pub(crate) fn verify_authority(endpoint: &str) -> io::Result<()> {
    let Some((name, port)) = endpoint.rsplit_once(':') else {
        return Err(invalid(
            "TLS endpoint must be a DNS name or IPv4 address followed by a port",
        ));
    };
    if name.len() > 253
        || !name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
        || !matches!(port.parse::<u16>(), Ok(1..))
        || !port.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(invalid(
            "TLS endpoint must be a DNS name or IPv4 address followed by a nonzero port",
        ));
    }
    Ok(())
}

pub(crate) fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
