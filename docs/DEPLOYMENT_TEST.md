# Light deployment test

**All previews use mock simulation data and synthetic benchmark workloads.**
The following checks exercise installation, input, display, and the lab workflow.
The physics kernel is still a scaffold. No kernel or runtime baseline has been
established.

The terminal opens a paused mock session. The browser uses the same Rust
client contracts through an HTTP host. Browser benchmark timings measure the
mock workload on that host.

| Device | Open Light | First run |
| --- | --- | --- |
| Browser, iPhone, iPad, Android | Open the private HTTPS preview | Select **Let there be light**, then **Step** or **Run benchmark** |
| iPhone and iPad development build | Open the native app project in Xcode | Install on a device and verify the lab in airplane mode. See the [iOS build guide](../packaging/ios/README.md). |
| Windows | Download the ZIP for the device and extract it | Open `Light.exe` |
| macOS | Download the Apple Silicon or Intel ZIP when available | Extract and open `Light.app`, which starts the lab in Terminal |
| Linux | Download the archive for the machine's architecture | Extract and run `./light` in the Light directory |
| Android app | Download and open the preview APK | Install **Light Engine Preview** and tap **Let there be light** |
| Android terminal | Download the ZIP for the phone's Android ABI | Follow its included Termux instructions and run `sh ~/light-android-arm64-v8a/run.sh` on a typical ARM64 phone |
| Linux container | Download the matching OCI archive | Load it into Docker or Podman and run it with an interactive terminal |

For example, the Linux x86-64 image opens with these commands.

```sh
docker load -i light-oci-x86_64-unknown-linux-gnu.tar.gz
docker run --rm -it localhost/light-release-preview:x86_64-unknown-linux-gnu
```

The terminal lab opens on **Let there be light**. Press **4** to open
Benchmarks, **r** to run the selected workload, and **q** to quit. For an
automated acceptance check, run `light --smoke-bench`.

For a local browser test, start the web host and open it in a browser.

```sh
cargo run --release --locked -p light_web_host -- --bind 127.0.0.1:8080
```

The deployment gateway binds to loopback and serves the browser host and
package downloads through one password-protected endpoint. Run it with
`python ci/serve-release-preview.py --packages <artifact-directory>
--password-file <local-password-file>`. Keep the password outside version
control. A temporary HTTPS tunnel ends when its process or host stops.

The [compatibility workflow](../.github/workflows/CI.yml) packages desktop,
Linux OCI, and Android terminal builds after their configured checks. An
archive, a successful link, a smoke run, and a clean-device install each supply
different evidence. macOS public distribution needs signing and notarization.
An Android terminal ZIP uses Termux. An iPhone or iPad uses the browser
preview for this deployment test.

The Android APK packages the terminal launcher and mock lab for Arm64, Armv7,
x86-64, and x86. It uses a preview signing key and runs on the device after
installation. Tap **Benchmarks** and then **Enter** to run the selected
workload.

## Verification of the deployed preview

Every published package was downloaded over HTTPS and matched its SHA-256
sidecar and the local release bytes. The application, download index, API, and
APK returned an authentication challenge when accessed without credentials.

| Deployment | Runtime evidence | Checks still open |
| --- | --- | --- |
| Web | Chromium with a Pixel 7 profile, WebKit with iPhone 15 and iPad Mini profiles, and Firefox at a phone-sized viewport. Each opened the deployed mock lab, advanced a tick, and completed 24 benchmark samples. | Physical iOS Safari and Android browser runs. |
| Windows x64 and x86 | Freshly extracted archives each passed two benchmark smoke runs on Windows x64. The x86 process ran through WOW64. Both packages previously passed the interactive launcher and lab flow. | Windows on Arm execution and a Windows container host. The Arm ZIP passed PE architecture and import checks. |
| macOS | Both archives passed checksum, ZIP, Mach-O architecture, and executable permission checks. Both binaries target macOS 15 or later. | Launch on Intel and Apple silicon. Apple silicon is ad hoc signed and Intel is unsigned. The bundles need notarization for release. |
| Linux standalone | Each of x86-64, x86, Arm64, Armv7, and RISC-V 64 ran from its extracted archive through the launcher, sample, benchmark, and quit. Tests used Podman in WSL with QEMU user emulation for Arm and RISC-V. | Native hardware runs for the emulated targets. |
| Linux containers | Docker Engine 29.9.3 loaded each of the five published image archives and completed the same interactive flow in WSL. Arm64, Armv7, and RISC-V 64 used QEMU user emulation. | Native hardware runs for the emulated targets. |
| Android | The compatibility build completed the 100-sample interactive benchmark on Android 7 x86 with stock Chromium 52 WebView, Android 15 x86-64, and Android 15 using its Arm64 translation layer. The signed update installed over the original APK on Android 15. The update carries the same four native executables. | Physical ARM devices and Armv7 execution. |

The standalone Linux archives require glibc 2.39 for x86-64, x86, and
RISC-V 64, glibc 2.35 for Arm64, and glibc 2.34 for Armv7. The container
images include their own userspace.

The Android packager lowers the bundled terminal scripts to Chromium 52
syntax and supplies the DOM APIs needed by that WebView. The Android 7 test
also opened the on-screen keyboard using the app's **Keyboard** control and
used the soft `q` key to exit the Ratatui session.
