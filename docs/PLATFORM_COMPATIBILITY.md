# Platform compatibility

The [CI workflow](../.github/workflows/CI.yml) defines recurring checks for pull requests to `main`, pushes to `main`, and manual runs. Native jobs check formatting and Clippy, build the locked workspace in release mode, run the workspace tests, and execute both release programs. Container and mobile jobs report their own results. A configured job needs a successful execution before it establishes compatibility.

The aggregate `Compatibility` check succeeds when each configured verification group passes. It provides a stable check name for branch protection while the target matrix evolves.

`light_engine` exercises the current engine CLI scaffold. `light --smoke-bench` uses the normal dashboard action and benchmark runtime to run one mock workload with eight samples, then renders the results into Ratatui's in-memory backend. The result records the process OS, architecture, and pointer width. The pseudo-terminal check also launches the dashboard, selects Benchmarks, starts the workload from the keyboard, waits for completion, and exits. These checks establish that the current scaffold and synthetic workload run on the tested platform. Solver correctness, real kernel benchmark throughput, and GPU acceleration need separate tests.

## Native builds and tests

| Target triple | CI runner and execution | Local evidence |
| --- | --- | --- |
| `x86_64-pc-windows-msvc` | Windows Server 2022, x64 process | Release build, workspace tests, engine CLI, and mock benchmark passed on the Windows x64 host |
| `i686-pc-windows-msvc` | Windows Server 2022, 32-bit x86 process through WOW64 | Release build, workspace tests, engine CLI, and mock benchmark passed as x86 processes on the Windows x64 host |
| `aarch64-pc-windows-msvc` | Windows 11 Arm64 | Workspace source check passed. Native link, test, and run await hosted execution. |
| `x86_64-unknown-linux-gnu` | Ubuntu 24.04, x64 | Linux OCI evidence below |
| `aarch64-unknown-linux-gnu` | Ubuntu 24.04, Arm64 | See Linux OCI coverage |
| `x86_64-apple-darwin` | macOS 15 Intel | Workspace source check passed. Native link, test, and run await hosted execution. |
| `aarch64-apple-darwin` | macOS 15 Apple Silicon | Workspace source check passed. Native link, test, and run await hosted execution. |

## Container builds and execution

[Dockerfile.compat](../Dockerfile.compat) builds release binaries on the builder CPU, uses the target GNU linker for cross builds, and packages the resulting binaries with the target architecture's Debian runtime. CI executes both programs from each image, checks reported architecture and bitness, and exercises the dashboard through a pseudo-terminal. All five Linux images passed the interactive check locally, with QEMU for the four foreign architectures.

| OCI platform | Rust target triple | CI execution | Local evidence |
| --- | --- | --- | --- |
| `linux/amd64` | `x86_64-unknown-linux-gnu` | Native x64 runner and pseudo-terminal | OCI build, both executable smokes, and interactive benchmark passed with Podman in WSL |
| `linux/arm64` | `aarch64-unknown-linux-gnu` | Native Arm64 runner and pseudo-terminal | OCI build and both executable smokes passed under QEMU user-mode in Podman/WSL |
| `linux/386` | `i686-unknown-linux-gnu` | x64 Linux runner with QEMU setup | OCI build and both executable smokes passed under QEMU user-mode in Podman/WSL |
| `linux/arm/v7` | `armv7-unknown-linux-gnueabihf` | QEMU user-mode execution | OCI build and both executable smokes passed under QEMU user-mode in Podman/WSL |
| `linux/riscv64` | `riscv64gc-unknown-linux-gnu` | QEMU user-mode execution | OCI build and both executable smokes passed under QEMU user-mode in Podman/WSL |

The [Windows container recipe](../Dockerfile.windows) packages the x64 and x86 MSVC release binaries from the Windows build job in an x64 Server Core image. CI runs both process architectures in the container. The local Windows tests establish host execution. Windows container execution awaits its hosted run. The x86 lane represents a 32-bit application on a 64-bit Windows kernel. The Arm64 Windows lane uses a native Windows runner.

## Mobile, browser, embedded, and consoles

| Target | CI evidence requested | Coverage boundary |
| --- | --- | --- |
| `x86_64-linux-android` | NDK release link against API 24 and execution of both programs on an API 35 Android emulator | Emulator shell execution |
| `aarch64-linux-android` | NDK release link against API 24 | ARM64 Android runtime needs an emulator or device |
| `armv7-linux-androideabi` | NDK release link against API 24 | ARMv7 Android runtime needs an emulator or device |
| `i686-linux-android` | NDK release link against API 24 | x86 Android runtime needs a compatible emulator or device |
| `aarch64-apple-ios` | Release build of the workspace against the iOS SDK | Device execution needs an app entry point, packaging, and signing |
| `wasm32-unknown-unknown` | Compile the current engine library | Browser use needs a frontend and replacements for the terminal and native process/thread assumptions |
| `riscv32gc-unknown-linux-gnu` | Pinned nightly source check for engine library and contracts | That check passed locally. The workspace TUI check hit a `parking_lot_core` dependency on `libc::SYS_futex`. The headless benchmark check hit unavailable 64-bit atomics. Linked executables and runtime need additional porting and a compatible sysroot. |
| RV32 bare metal | Future work | Needs an explicit `no_std` port and a host for observation. |
| PS5, Xbox Series, and Switch | Future work | Console verification needs the platform SDK, target ABI, and access to suitable hardware or a development kit. |

Local workspace source checks passed for all four Android ABIs and iOS in the
table. The engine library built for WebAssembly. The mobile SDK link, Android
emulator run, and hosted matrix results await GitHub Actions. A Linux OCI image
can run on macOS through a Linux VM. macOS compatibility comes from the Darwin
runner jobs. [Docker multi-platform builds](https://docs.docker.com/build/building/multi-platform/) · [Rust platform support](https://doc.rust-lang.org/rustc/platform-support.html) · [GitHub-hosted runner reference](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)

## Product release acceptance

Supported devices should open Light through their normal app or launcher entry
point. Packaging should select the matching build. A first session should offer
one understandable sample to explore, a clear action to begin, and a reliable
way to return or exit. Build targets, SDKs, and container options belong in
engineering diagnostics.

Count actions and elapsed time from discovery to the first interaction with
real simulation state. Record installation and launch separately so the team can
see where users wait or make decisions. Show a useful sample immediately and
make a state change visible when the user acts. Record the exact state and its
provenance so the same experience can be inspected in the lab.

For each release platform, verify installation, launch, sample interaction,
exit, and relaunch on a clean machine or representative device with the intended
package. Keep optional laboratory detail within reach, including provenance,
measured cadence, and the exact state behind an observation. Give installation
and runtime failures concise explanations and a clear recovery step.

The [deployment test guide](DEPLOYMENT_TEST.md) describes the browser host,
desktop and container packages, and Android preview. Clean-device installation
and launch evidence belongs with each release.

## Reproduce the checks

From the repository root on a Windows x64 machine with the MSVC build tools and the i686 Rust target installed:

```powershell
cargo test --workspace --locked --target i686-pc-windows-msvc
cargo build --workspace --release --locked --target i686-pc-windows-msvc
'q' | & .\target\i686-pc-windows-msvc\release\light_engine.exe
& .\target\i686-pc-windows-msvc\release\light.exe --smoke-bench
```

From a Linux x64 Docker host with Buildx:

```sh
docker buildx build --load --platform linux/amd64 -f Dockerfile.compat -t light-compat:amd64 .
docker run --rm --entrypoint /usr/local/bin/light_engine light-compat:amd64 </dev/null
docker run --rm light-compat:amd64 --smoke-bench
python3 ci/terminal-smoke.py docker run --rm -it light-compat:amd64 --session --benches mock
```

For a foreign Linux architecture, select the OCI platform above and run on a matching host or with the corresponding QEMU handler available. Podman accepts explicit `BUILDPLATFORM` and `TARGETPLATFORM` build arguments. When using cached bases across architectures, resolve and tag the target Debian image separately and pass it as `RUNTIME_IMAGE`. The executable smoke verifies the result beyond the OCI image metadata.
