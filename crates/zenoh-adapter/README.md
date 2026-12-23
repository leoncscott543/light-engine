# Light Zenoh peers

Run the persistent mock backend from the repository root.

```sh
cargo run --locked -p light_zenoh --features host --bin light-zenoh-host
```

The host listens on `127.0.0.1:7447`. Set `--listen <address:port>` to choose
another loopback port or `--seed <number>` to choose the mock data. Each client
attaches explicitly. Closing or rebuilding a client leaves the backend process
and its simulation running. Restarting the host starts a new mock session.

The client transport is the `transport` feature. `host` also compiles the mock
and benchmark providers. The default workspace build carries neither feature.
The transport uses the Light `SimConnection` and `BenchClient` contracts.
Commands and particle queries use Zenoh query/reply. Actual observations and
benchmark events use Zenoh pub/sub. On attach, the peer receives the current
snapshot, the latest 32 simulation logs, and up to 128 events from the most
recent benchmark. A sequence watermark lets a client recover a missed final
event even when the provider is idle. The existing client handles reconnect
after a host restart and report a new backend identity and Ready snapshot.
Commands are checked against the backend identity. A command with an unconfirmed
outcome is never replayed automatically.

Use `Peer::open(address)` once in a composition host and `peer.attach()` for
each view. These views share the Zenoh session and have independent bounded
subscriptions and client workers. `Connections.current_identity.current()`
reports the latest attached backend identity and returns `None` during reconnect.

The versioned binary wire encoding preserves nonfinite floating-point values
used by the particle histogram. Encoding and decoding may copy. Arrow IPC
and shared-memory transport would require additional negotiated capabilities.

The optional Linux `shm` test exercises a separate data path. A producer
allocates a Zenoh POSIX shared buffer and writes a 64 KiB pattern directly into
it. A second process verifies the shared-memory backing and reads the pattern
through the borrowed slice. Implicit copying into SHM is disabled in the test.
The typed simulation streams continue to use the binary wire codec.

## Private remote access

Run the backend on the remote machine and use its existing authenticated SSH
access to forward a local port. The peer connects to `127.0.0.1:7448` on the
client machine while the tunnel is open.

```sh
ssh -N -o ExitOnForwardFailure=yes -L 127.0.0.1:7448:127.0.0.1:7447 user@host
```

Zenoh multicast and gossip are disabled. The transport rejects non-loopback
addresses and holds at most eight simultaneous transport sessions. The local
socket is available to local accounts with access to its TCP port. SSH
authenticates the remote path.

For a direct private-network peer, build the `tls` feature and supply the
application CA and a server certificate and key. The listener requires a
concrete unicast address. The host and client both require valid certificates
issued by the configured CA. The client verifies the address against the
server certificate's subject alternative name.

```sh
cargo run --locked -p light_zenoh --features host,tls --bin light-zenoh-host -- \
  --listen 192.168.50.12:7447 --ca light-ca.pem --cert light-host.pem --key light-host.key
```

Connect with `Peer::open_tls("light-host.example:7447", &credentials)` or
`connect_tls("light-host.example:7447", &credentials)`. Use a DNS name or IPv4
address matching the certificate. A peer signed by this CA can read state and
send commands, so use a dedicated CA and issue client credentials only to
trusted operators. Keep the certificate keys outside the source checkout.

## Verification

```sh
cargo test --locked -p light_zenoh --features host --test peer
cargo test --locked -p light_zenoh --features host,tls --test tls
cargo test --locked -p light_zenoh --features shm --test shm
```

The integration test runs a separate host process and checks two native peer
attachments, multiple views on one session, a shared step, a correlated
particle result, benchmark streaming, history after reattachment, and recovery
on the same client handles after the host restarts. The TLS test uses OpenSSL
on Linux to issue ephemeral certificates. It verifies authorized attachment
and rejection of a client without a certificate.
