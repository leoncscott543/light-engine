
# Light Engine

Light Engine is a product for exploring physical simulation. The current
checkout provides a terminal laboratory and an experimental Rust kernel
scaffold for SIMD-oriented, structure-preserving particle simulation.

The [API guide](docs/API_ARCHITECTURE.md) describes how the dashboard,
runtime, and peer clients share simulation and benchmark state.

See [platform compatibility](docs/PLATFORM_COMPATIBILITY.md) for native builds,
container runs, mobile SDK lanes, and target-specific verification evidence.
The [deployment test guide](docs/DEPLOYMENT_TEST.md) covers the browser preview,
download packages, and first-run steps.

## Alpha Focus

The first phase is intentionally narrow:

- Multivector-valued particle state initially using grades 0 through 2
- Spatially ordered AoSoA storage for cache locality and SIMD execution
- Hamiltonian evolution on a defined symplectic state space
- Energy, momentum, determinism, and numerical-stability validation
- Headless and cross-platform development on Linux, macOS, and Windows

## Build

Requires a stable Rust toolchain supporting edition 2024.

```sh
cargo check --workspace --locked
cargo test --workspace --locked
```

## Current Status

This is a scaffold, not a validated simulation kernel. The kernel library is a
placeholder. The `light` terminal dashboard provides Overview, Simulation,
Particles, Benchmarks, Processes, Logs, and Telemetry tabs with per-field data
provenance, six palettes, persistent scroll positions, and independent snapshot
and render rates. Simulation quantities are explicitly synthetic mock data.
Passing build checks does not establish numerical accuracy or SIMD performance.

The workspace separates shared interfaces (`light_contracts`), mock simulation
and workloads (`light_mock`), simulation execution (`light_runtime`), benchmark
execution (`light_bench`), and the dashboard (`light_tui`). Simulation and
benchmarking have independent client interfaces. Benchmarks run on a dedicated worker with cancellation and reported
workload failures; the built-in kernel benchmark registry is still empty.

## Open Light

Run the `light` binary in a terminal, or open the packaged console executable
(`light.exe` on Windows). Select **Let there be light** to open the lab with a
paused sample session. The launch visual responds to the arrow keys.

```sh
cargo run --locked -p light_tui --bin light
```

For a Linux container on your current architecture:

```sh
docker build -f Dockerfile.compat -t light-lab .
docker run --rm -it light-lab
```

## Run the Dashboard Directly

Run in an interactive terminal:

```sh
cargo run --locked -p light_tui --bin light -- --session
cargo run --locked -p light_tui --bin light -- --session --fps 60 --snapshot-hz 20 --theme dark-lab
cargo run --locked -p light_tui --bin light -- --seed 0x1234 --benches mock
cargo run --locked -p light_tui --bin light -- --benches builtin
```

`--session` creates an idle mock session at startup. Without it, create a session
from the dashboard. `--seed` selects seeded mock data; `--benches builtin` shows
the currently empty kernel workload list instead of synthetic workloads.
Use `--help` to inspect options without entering terminal mode.
`--fps <1-240>` sets the UI target frame rate (default: 30), independently of
the simulation's steps per second.
`--snapshot-hz <1-120>` caps stepped-snapshot delivery (default: 20 Hz).
Automatic heatmap and particle acquisition targets 120 queries per second while
the Particles tab is visible; actual throughput depends on query completion.
`--theme` accepts `dark-lab`, `spectrum`, `blue`, `amber`, `sage`, or `graphite`.

- `1`-`7` or Tab: switch tabs; `t`/`T`: cycle palettes; `?`: help; `q` or Ctrl+C: quit.
- Space: run/pause; `n`: create a session; `.`: step once.
- Simulation: arrow keys select/adjust configuration; `R`: recreate; `D`: destroy.
- Benchmarks: Enter: run; `x`: cancel; arrows: sample count; `[`/`]`: warmup;
  `{`/`}`: iterations per sample.
- Logs: `f`: follow; `v`: minimum level; `c`: clear.

Tabs and displayed controls also support mouse clicks. Reported simulation
invariants and performance are synthetic, not measurements of a physics kernel.
See the [laboratory dashboard guide](docs/TUI_LABORATORY.md) for evidence
semantics, timing definitions, compact layouts, and reproducible visual review.

Press `i` to inspect a frozen copy of completed simulation values, or the selected
particle on the Particles tab. The inspector shows round-trip decimal text and
exact hex, binary and byte encodings alongside field provenance. `Enter` samples once, `p` switches
source, arrows select fields, and `[`/`]` scroll details. Integer widths and
binary64 special values are preserved. Register capture currently reports
unavailable; the contracts for future collectors and bit mappings are documented
in [Value bits and register evidence](docs/REGISTER_EVIDENCE.md).

## Development

### Linux workspace and Windows hardware runs

Keep the checkout in a normal WSL distribution's Linux filesystem. To open
it in VS Code, use **Dev Containers: Reopen in Container** or run
`devcontainer open <WSL checkout path>` from Windows. The container uses the
same mounted checkout for edits, the TUI, and tests. It forwards port 8080
for local browser development.

On Windows, use `ci/run-windows-native.ps1` from PowerShell for local hardware
work. It builds the current checkout with the native MSVC Rust toolchain,
including uncommitted edits, and opens the native TUI. Add `-Smoke` for a
headless mock benchmark. It uses a temporary Windows source snapshot and a
separate Cargo cache, so the WSL checkout stays the source of truth.

For Linux CUDA development, use the Windows NVIDIA driver exposed in WSL
and pass `--gpus all` to Docker when the container needs it. Use the native
Windows path for Windows graphics, peripheral APIs, and hardware reference
measurements. The bundled mock benchmark currently exercises CPU workloads.

### Live dashboard development

Start the development peer and the dashboard in an interactive terminal.

```sh
cargo run --locked -p light_tui --no-default-features --features peer --bin light-dev -- --session --fps 60
```

In VS Code, **Light: live development** is the default build task. Open
**Light: studio** in a second terminal to see edited paths, build times,
diagnostics, and the last built and active generations. Press **A** in the
studio to pause or resume automatic updates and **B** to build manually.
Both controls also respond to clicks.

**Ctrl+N** opens another view of the same backend in the current terminal.
The header **+** does the same thing. **Ctrl+]** or a click on the view count
switches views, and **Ctrl+W** closes the active view. To open a
separate terminal, run `light --connect <address>` with a peer-enabled binary.
The studio shows the address. For a backend that stays up independently of
the dev supervisor, run the [Zenoh host](crates/zenoh-adapter/README.md)
separately and pass `--connect <address>` to `light-dev`. The
[MCP adapter](crates/mcp-host/README.md) can attach to that same backend.

For a native client connecting across hosts, build with `peer-tls` and
pass `--connect-tls light-peer.json`. Use the server name on its certificate.
The credential paths may be relative to the profile file.

```json
{"endpoint":"light.example:7447","ca":"light-ca.pem","cert":"client.pem","key":"client-key.pem"}
```

Edit `apps/tui/presentation/title.txt` to update the running header without
compiling. The optional [VS Code editor bridge](infra/editor-preview/README.md)
streams valid unsaved title text into the same preview. Saving the title
works from any editor. Presentation updates retain the current process,
active view, and backend. Pausing automatic updates holds the current
title until you resume or run a manual build.

The launcher polls file contents every 100 ms and debounces saves for 300 ms.
It watches Rust sources and Cargo manifests/lockfiles under `apps`, `crates`,
and `src`, plus the root manifests, Rust toolchain files, and `.cargo` build
configuration and the root build script. New, deleted, and renamed files are detected. Build output,
Git metadata, local environment files, and editor temporary files are ignored.
With a peer connected, kernel, mock-provider, and benchmark-provider edits
are listed in Studio without scheduling a TUI rebuild.

On a change, Cargo compiles a replacement **while the current dashboard keeps
running**. A failed build, missing compiler, or missing build artifact leaves
that same process and its simulation state untouched. Only a successful,
up-to-date build requests graceful shutdown and launches the staged replacement.
Edits during compilation invalidate its result and schedule another build.
Quitting the dashboard stops the watcher, including an active compiler.

The upper-right build badge shows amber **pending** / **compiling** with a
clockwise rectangular animation, green **build ok**, or red **build failed**.
Animation is time-based, not tied to simulation ticks or UI FPS. Status file
sampling happens on a separate thread; the render loop never waits on it.
Standalone launches show **build --**, and an unreadable status record shows
**build unknown** with an error in Logs rather than terminating the dashboard.
The tiny animation uses Ratatui directly, without an additional widget dependency.

Compiler output goes to `target/simtui-dev/build.log` rather than corrupting the
live terminal. Builds use `--locked`; intentionally changed dependencies may
require updating the lockfile separately. Compilation artifacts live in
`target/simtui-dev/build`. The launcher copies successful executables to
per-session live paths, so Cargo never overwrites a running executable on Windows.

Compiled Rust edits use **staged process replacement**. The retiring UI
checkpoints each view's tab, theme, query and draft, selected benchmark, and
telemetry scroll. Its replacement restores those fields and attaches to the
same peer. The host owns the simulation and benchmark data, so UI replacement
preserves that state. A separately started host can restart independently;
each attached UI can report loss of the connection and resynchronize once
the peer is reachable. The supervisor's bundled peer uses the mock provider.
Quitting the last view stops the watcher and its bundled peer. If the very first build fails,
there is no dashboard yet; the launcher reports the log path and waits for edits
(Ctrl+C stops it). Restart the launcher after editing its own source.

Focused watcher, shutdown-handshake, and child-process lifecycle tests:

```sh
cargo test --locked -p light_runtime -p light_tui
```

### Backend/UI execution boundary

The dashboard consumes the nonblocking `SimConnection` contract, not the
backend's executable `SimClient` interface. `light_runtime::SimRuntime` owns
backend construction, commands, advancement, particle filtering/statistics/
histograms, and process sampling on a dedicated `light-sim` thread. The
benchmark runtime has its own independent worker. The app and renderers never
invoke simulation data generation.

The UI submits bounded commands and at most one particle query, drains
notifications without waiting on locks, and draws the last completed data at
its own `--fps` target. Simulation snapshots coalesce rather than accumulating
a render backlog. Notification batches are bounded; overflow is explicitly
reported in Logs, while command acknowledgments and query completions are
retained. Inputs are also bounded per frame, so input floods cannot monopolize
the render loop. Repeated simulation controls report pending work until the
previous command batch completes.

Particle queries display a loading/refreshing status, keep the last completed
frame while working, and discard results invalidated by query, viewport, or
session changes. Backend errors and worker panics are surfaced in the UI.
Shutdown requests worker cancellation without waiting indefinitely for a
backend call that cannot be interrupted.

This isolates backend latency; it is not a hard real-time guarantee against
slow terminal output, expensive drawing, OS scheduling, or CPU saturation.
The displayed UI frame timing lets you inspect actual achieved cadence.
Tests cover blocked backend initialization, advancement, commands, particle
queries, and process sampling, plus input/render responsiveness, queue bounds,
stale results, failures, and FPS validation.

CI checks formatting, Clippy, release builds, and tests for the entire workspace
on Linux, Windows, and macOS. Run the same checks before opening a pull request:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --workspace --release --locked
cargo test --workspace --locked
```

For the development container, build the root Dockerfile or reopen the workspace
with VS Code Dev Containers. Docker availability and a successful image build
are separate requirements from passing native Rust tests.

See [CONTRIBUTING.md](CONTRIBUTING.md) for branch, commit, issue, and PR conventions.
When adding workspace crates, list usable members explicitly rather than
including empty future crate directories.
