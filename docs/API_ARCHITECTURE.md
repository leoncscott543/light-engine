# Light API and execution boundaries

Light is a product with interchangeable presentations over an authoritative
backend. The same session should be inspectable from the lab, Studio, a CLI,
or another client without requiring the backend to know which client is present.
Kernel-free product prototyping is a deliberate part of development.

## Required dependency direction

| Layer | Owns | Interface |
| --- | --- | --- |
| UI and UX | Input, focus, viewport, local selection, formatting, and rendering | Public client commands, queries, observations, and capabilities in `light_contracts` |
| Composition host | Configuration, provider selection, endpoint construction, and worker lifetime | Supplies client handles to the presentation; assembles concrete providers at startup |
| Runtime | Admission, cancellation, scheduling, delivery, host budgets, and instrumentation | Implements the public client endpoints and drives provider interfaces |
| Kernel, query providers, and mock pool | Authoritative physical or synthetic state, computations, storage, and query implementation | Implements provider interfaces; publishes typed results and provenance |
| Contracts | Shared descriptive types, command and query signatures, outcomes, and capabilities | One Rust library, independent of renderer, storage format, and executor |

**Every production UI surface talks through the Light API contract.** It may
transform observations for display and keep presentation state. Access to
concrete kernel types, Arrow buffers, DataFusion plans, mock generators, and
runtime internals belongs behind provider or host adapters. A backend never
imports a UI or depends on the application scheduler above it. Contract types
should keep Rust, Tokio, and transport choices from leaking into user concepts.
Within the shared library, distinguish the client surface from the provider
interface so a presentation cannot accidentally drive a blocking provider.

The interface should read like the user's task: start, pause, step, inspect.
State carries units, stable identity, scope, source, and sample time where
applicable. Preserve per-field provenance. Separate command acceptance from
completion, correlate query results to their requests, and represent unavailable
capabilities explicitly. Use immutable completed observations across workers.
A client can attach to an existing session and reconstruct its view from these
observations. Session ownership belongs to the backend. Client detachment and
backend shutdown are separate lifecycle events. Cross-process persistence and
recovery require an explicit storage and session-lifetime contract.

## Runtime and responsiveness

- Give Ratatui its own input and render worker. Orchestrate simulation,
  queries, and benchmarking in independent Tokio tasks or services outside
  the UI. Blocking terminal I/O and CPU-intensive work belong on dedicated
  threads or explicitly bounded blocking pools. Async execution alone
  does not supply CPU isolation or a scheduling budget.
- Drive rendering from input, resize, and changed observations. Coalesce
  superseded snapshots. Give accepted commands and terminal outcomes reserved
  delivery capacity or explicit rejection when capacity is unavailable.
  UI input must remain responsive while a solver or query is busy.
- The host adapter owns display and device capability discovery. Record the
  source and observation time of a refresh estimate and support unknown
  refresh for remote sessions, containers, and ambiguous monitor ownership.
  Treat detected refresh and measured terminal throughput as distinct signals.
  Use both when available, together with render cost, to pace changing frames.
  Refresh rate is a presentation target; no redraw is needed for an unchanged
  frame. Do not drive simulation tick rate from display refresh.
- Keep separate budgets for solver, queries, observation delivery, rendering,
  and benchmarks. Report queue depth, command latency, snapshot age, dropped or
  coalesced samples, and frame time. Reduce optional background load or
  snapshot delivery under contention. Make any user-visible degraded mode
  explainable through capabilities and telemetry.

## Mock and live providers

The `mock` feature is enabled by default in the current development build.
Synthetic sessions use the same public contract as real providers and keep
their source visible per field. The provider pool owns fixture generation and
seed selection. UI code never generates physical or measurement values.
The build without default features checks that the production mock edge
can be removed. A build without a configured provider reports that state
explicitly. Live and mock provider selection belongs in the composition host.

## Current implementation and migration

`light_zenoh` binds the existing contracts to a versioned peer protocol.
One host owns the mock simulation and benchmark workers. Each attachment
gets the same backend identity, capabilities, and current state, then receives
updates through the bounded peer stream. The native terminal and stdio MCP
host are clients of that connection. See the [peer protocol and connection
examples](../crates/zenoh-adapter/README.md).

Development UI replacement and the peer lifetime are independent. The
terminal checkpoints presentation preferences during a successful handoff.
The separate Studio reads the supervisor's local status and requests builds
through its local control files. Title edits travel through a small optional
editor bridge and reach the current renderer without a Rust build.

Version 1 serializes typed control and observation records with bincode.
Bulk Arrow data needs its own negotiated buffer and lifetime contract. On
one host, a producer can write directly into a shared-memory region and
publish a descriptor that readers map. Across hosts, the bytes have to
travel over the transport. Arrow IPC, copy counts, shared-memory ownership,
fallback behavior, and backpressure are separate acceptance work.

`SimConnection` and `BenchClient` are the client-facing seams. `SimClient`
is the lower-level simulation provider interface. The lab views consume the
client contracts. The standalone `light` binary and its fixtures still
construct their in-process mock providers. The peer-enabled development build
can omit that edge entirely. Each attached terminal view owns a Tokio state
task and an independent subscription on a shared peer. The foreground
terminal owns input and Ratatui rendering. The mock simulation and benchmark
providers retain their existing worker threads. Host display discovery and
display-aware performance remain to be validated on native devices.

1. Move composition and provider integration fixtures into a host package.
   Compile the UI independently with contract fakes. Keep the first host
   in-process. Keep the contract transport-neutral so a separate process can
   be evaluated if shared sessions, durable state, or fault isolation require it.
2. Introduce Tokio supervision around independent workers with bounded input
   and completion lanes. Move benchmark construction and joins off the
   UI path before changing scheduling.
3. Add host capability and presentation evidence to the contracts. Compare
   input-to-display latency, frame pacing, and snapshot age under concurrent
   solver and benchmark load on representative native terminals. Exercise
   unknown refresh, a refresh change, and a slow terminal with a fake clock.
4. Validate switching providers through the same API and then connect the
   owner-approved real kernel. Add Arrow or DataFusion behind a semantic
   provider when its lifetime and query contracts are defined.

Claude owns architecture design and engineering proposals. Codex coordinates
and verifies integration. Kernel design and implementation remain owner-led.
