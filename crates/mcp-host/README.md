# Light MCP adapter

Run `light-mcp` as a local stdio server while a Light Zenoh host is listening.
The MCP process connects to the existing backend. It uses the same public
simulation contract as the TUI and keeps the backend running when it exits.

Start the mock host in its own terminal if one is not already running.

```sh
cargo run --locked -p light_zenoh --features host --bin light-zenoh-host
```

Build the MCP executable from a second terminal.

```sh
cargo build --locked -p light_mcp_host --features mcp-stdio
```

Use the absolute path to `target/debug/light-mcp` as your MCP client's command.
The default backend endpoint is `127.0.0.1:7447`. Pass `--connect` and a
loopback socket address for a different local endpoint. The adapter exchanges
MCP messages over standard input and output.

- `light_status` reports backend availability, instance and generation,
  session state, and the observation schema version.
- `light_snapshot` reads the latest completed observation with its data
  provenance, units, and field metadata. It reports when there is no session
  or the backend is unavailable.

While the peer reconnects, status reports the backend as unavailable and the
identity fields are null. After reconnection, both tools report the attached
backend identity with its own observations.

Both tools are read-only. Standard Light builds leave the MCP adapter disabled.
