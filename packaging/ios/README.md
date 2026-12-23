# Light for iPhone and iPad

Light's iOS app links the Rust host into the application. Ratatui renders the
same launcher, mock lab, and benchmark screens as the terminal app. UIKit
draws the styled cells and sends taps into the shared Ratatui hit map.
The mock workloads execute in-process. The app needs no network connection.

## Open in Xcode

On a Mac with Xcode and Rust installed through rustup, run these commands from
the Light repository root.

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
open packaging/ios/Light.xcodeproj
```

On an Intel Mac, install `x86_64-apple-ios` for its simulator. Select the
**Light** scheme and an iPhone or iPad. For a physical device, select your
development team in **Signing & Capabilities**, select the device, and
choose **Run**.

Xcode's build phase selects the correct Rust target, builds the locked
release library, and links it into `Light.app`. It uses the standard Arm64
iOS CPU baseline, which lets one device binary run on supported A-series and
M-series devices. The deployment target is iOS or iPadOS 16.

## First run

Tap **Let there be light**, open **Benchmarks**, select a workload, and tap
**Run**. Verify the progress completes. From **Overview**, tap **Step** to
advance the mock simulation. On a physical device, repeat in airplane mode
to confirm the lab runs locally.

The Rust archive and host tests can run on Windows. Xcode signing, app
linking, and simulator and device execution require an Apple runtime.

## Local design preview

Build the same Rust C ABI as a dynamic library on the development host, then
run the local preview. The example uses Windows paths.

```powershell
cargo rustc --locked -p light_ios_host --lib --crate-type cdylib
python packaging/ios/design-preview.py target/debug/light_ios.dll
```

Open `http://127.0.0.1:18293/` and choose a phone viewport in the browser.
This harness displays real Ratatui frames and dispatches taps to the same
Rust host. Its browser drawing approximates UIKit layout. Use an iOS
Simulator or a physical device to verify Apple rendering and input.
