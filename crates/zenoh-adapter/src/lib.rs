//! Native Zenoh peer adapter for the Light contracts.

#![cfg(feature = "transport")]

mod client;
#[cfg(feature = "host")]
mod host;
#[cfg(feature = "tls")]
mod tls;
mod wire;

#[cfg(feature = "tls")]
pub use client::connect_tls;
pub use client::{Connections, Peer, PeerIdentity, connect};
#[cfg(feature = "host")]
pub use host::serve;
#[cfg(all(feature = "host", feature = "tls"))]
pub use host::serve_tls;
#[cfg(feature = "tls")]
pub use tls::TlsCredentials;
pub use wire::{BackendIdentity, Capabilities};
