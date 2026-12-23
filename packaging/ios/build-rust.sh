#!/usr/bin/env bash
set -euo pipefail

repository="$(cd "$SRCROOT/../.." && pwd)"
output="$DERIVED_FILE_DIR/light-ios"
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="$output/cargo"
mkdir -p "$output"

if ! command -v cargo >/dev/null || ! command -v rustup >/dev/null; then
    echo "error: Install the Rust toolchain with rustup before building Light." >&2
    exit 1
fi

cd "$repository"
archives=()
read -r -a architectures <<< "${ARCHS:-${CURRENT_ARCH:-}}"
for architecture in "${architectures[@]}"; do
    case "$PLATFORM_NAME:$architecture" in
        iphoneos:arm64) target=aarch64-apple-ios ;;
        iphonesimulator:arm64) target=aarch64-apple-ios-sim ;;
        iphonesimulator:x86_64) target=x86_64-apple-ios ;;
        *) echo "error: Unsupported Light iOS build: $PLATFORM_NAME:$architecture" >&2; exit 1 ;;
    esac
    if ! rustup target list --installed | grep -Fxq "$target"; then
        echo "error: Install the missing Rust target with: rustup target add $target" >&2
        exit 1
    fi
    cargo build --locked --release -p light_ios_host --lib --target "$target"
    archives+=("$CARGO_TARGET_DIR/$target/release/liblight_ios.a")
done

case "${#archives[@]}" in
    0) echo "error: Xcode did not select an architecture for Light." >&2; exit 1 ;;
    1) cp "${archives[0]}" "$output/liblight_ios.a" ;;
    *) xcrun lipo -create "${archives[@]}" -output "$output/liblight_ios.a" ;;
esac
