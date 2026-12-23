#!/usr/bin/env python3
"""Install the Light preview APK and verify that its Ratatui process starts."""

import argparse
from pathlib import Path
import subprocess
import time


PACKAGE = "dev.lightengine.preview"


def check_apk(adb, apk, screenshot):
    def text(*command):
        return subprocess.check_output([adb, *command], text=True, timeout=75)

    print(text("install", "-r", str(apk)).strip())
    text("shell", "am", "force-stop", PACKAGE)
    launch = text("shell", "am", "start", "-W", "-n", f"{PACKAGE}/.LightActivity")
    if "Status: ok" not in launch:
        raise RuntimeError(f"Android did not start Light:\n{launch}")

    deadline = time.monotonic() + 20
    while time.monotonic() < deadline:
        lines = text("shell", "ps", "-A", "-o", "PID,PPID,NAME").splitlines()
        processes = [line.split(maxsplit=2) for line in lines[1:]]
        parents = {pid for pid, _, name in processes if name == PACKAGE}
        if any(parent in parents and name == "liblight_exec.so" for _, parent, name in processes):
            break
        time.sleep(0.3)
    else:
        raise RuntimeError("Light Activity opened without its native Ratatui child")

    image = subprocess.check_output([adb, "exec-out", "screencap", "-p"], timeout=20)
    if not image.startswith(b"\x89PNG\r\n\x1a\n"):
        raise RuntimeError("Android screenshot did not contain a PNG image")
    screenshot.parent.mkdir(parents=True, exist_ok=True)
    screenshot.write_bytes(image)
    print(f"Android APK smoke: installed, cold-launched the Activity and its Ratatui child, captured {screenshot}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("apk", type=Path)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--screenshot", type=Path, default=Path("target/light-android-apk-smoke.png"))
    args = parser.parse_args()
    check_apk(args.adb, args.apk, args.screenshot)


if __name__ == "__main__":
    main()
