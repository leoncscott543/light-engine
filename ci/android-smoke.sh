#!/usr/bin/env bash
set -euo pipefail

bin=target/x86_64-linux-android/release
adb push "$bin/light_engine" /data/local/tmp/light_engine
adb push "$bin/light" /data/local/tmp/light
adb shell chmod 755 /data/local/tmp/light_engine /data/local/tmp/light
adb shell 'printf "q\n" | /data/local/tmp/light_engine'
adb shell /data/local/tmp/light --smoke-bench | tee android-smoke.txt
grep -F 'light bench smoke: android x86_64 64-bit' android-smoke.txt
