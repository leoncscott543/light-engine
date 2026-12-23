#!/usr/bin/env python3
"""Build and package the existing Light terminal applications for Android."""

import argparse
import os
from pathlib import Path
import platform
import struct
import subprocess
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo


ROOT = Path(__file__).resolve().parent.parent
TARGETS = {
    "aarch64-linux-android": ("arm64-v8a", "aarch64-linux-android", 183, 2),
    "armv7-linux-androideabi": ("armeabi-v7a", "armv7a-linux-androideabi", 40, 1),
    "x86_64-linux-android": ("x86_64", "x86_64-linux-android", 62, 2),
    "i686-linux-android": ("x86", "i686-linux-android", 3, 1),
}
HOSTS = {"Linux": "linux-x86_64", "Darwin": "darwin-x86_64", "Windows": "windows-x86_64"}
MIN_API = 24


def build(target, compiler, ndk):
    host = platform.system()
    suffix = ".cmd" if host == "Windows" else ""
    linker = ndk / "toolchains/llvm/prebuilt" / HOSTS[host] / "bin" / f"{compiler}{MIN_API}-clang{suffix}"
    if not linker.is_file():
        raise SystemExit(f"Android NDK linker missing at {linker}")
    linker_variable = f"CARGO_TARGET_{target.upper().replace('-', '_')}_LINKER"
    env = dict(os.environ, **{linker_variable: str(linker)})
    subprocess.run(
        ["cargo", "build", "--locked", "--release", "--target", target,
         "-p", "light_tui", "--bin", "light", "-p", "light_engine", "--bin", "light_engine"],
        check=True, cwd=ROOT, env=env,
    )


def validate_elf(path, expected_machine, expected_class):
    data = path.read_bytes()
    if (len(data) < 64 or data[:4] != b"\x7fELF" or data[4] != expected_class
            or data[5] != 1 or struct.unpack_from("<HH", data, 16) != (3, expected_machine)):
        raise SystemExit(f"Unexpected ELF type or architecture in {path}")

    # The program interpreter identifies Android executables independently of ABI.
    if expected_class == 2:
        table = struct.unpack_from("<Q", data, 32)[0]
        size, count = struct.unpack_from("<HH", data, 54)
        expected_interp = b"/system/bin/linker64\0"
    else:
        table = struct.unpack_from("<I", data, 28)[0]
        size, count = struct.unpack_from("<HH", data, 42)
        expected_interp = b"/system/bin/linker\0"
    for index in range(count):
        entry = table + index * size
        if struct.unpack_from("<I", data, entry)[0] != 3:  # PT_INTERP
            continue
        start = struct.unpack_from("<Q", data, entry + 8)[0] if expected_class == 2 else struct.unpack_from("<I", data, entry + 4)[0]
        if data[start:start + len(expected_interp)] == expected_interp:
            return
    raise SystemExit(f"Android dynamic linker missing from {path}")


def zip_entry(archive, name, data, mode=0o644):
    entry = ZipInfo(name)
    entry.create_system = 3  # Unix permissions survive extraction in Termux.
    entry.external_attr = (0o100000 | mode) << 16
    archive.writestr(entry, data, compress_type=ZIP_DEFLATED)


def package(target, output, abi, machine, elf_class, target_dir):
    binaries = target_dir / target / "release"
    for name in ("light", "light_engine"):
        validate_elf(binaries / name, machine, elf_class)

    name = f"light-android-{abi}"
    output.mkdir(parents=True, exist_ok=True)
    destination = output / f"{name}.zip"
    pending = output / f"{name}.zip.tmp"
    with ZipFile(pending, "w") as archive:
        for binary in ("light", "light_engine"):
            zip_entry(archive, f"{name}/{binary}", (binaries / binary).read_bytes(), 0o755)
        zip_entry(archive, f"{name}/run.sh", (ROOT / "ci/android-run.sh").read_bytes().replace(b"\r\n", b"\n"), 0o755)
        zip_entry(archive, f"{name}/ABI", f"{abi}\n".encode())
        zip_entry(archive, f"{name}/LICENSE.md", (ROOT / "LICENSE.md").read_bytes())
        instructions = f"""# Light for Android ({abi})

Requires Android 7.0 (API {MIN_API}) or newer and a terminal such as Termux.

Download `{name}.zip` on the phone. Open Termux and run:

```sh
pkg install unzip
termux-setup-storage
unzip ~/storage/downloads/{name}.zip -d ~
sh ~/{name}/run.sh
```

Use Termux's private home directory for the extracted files. Press Enter at
**Let there be light** to open the mock lab, and `q` to quit. A wider terminal
or landscape orientation makes more lab controls visible.

Run `sh ~/{name}/run.sh --smoke-bench` to execute the mock benchmark check.
The separate `light_engine` binary is a command-line scaffold. The preview uses
mock data throughout and provides no kernel or runtime performance baseline.
"""
        zip_entry(archive, f"{name}/README.md", instructions.encode())
    pending.replace(destination)
    print(destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=TARGETS)
    parser.add_argument("--ndk", type=Path, help="path to an installed Android NDK")
    parser.add_argument("--output", type=Path, default=ROOT / "target/light-release")
    parser.add_argument("--package-only", action="store_true", help="use existing release ELF binaries")
    args = parser.parse_args()
    abi, compiler, machine, elf_class = TARGETS[args.target]
    target_dir = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
    if not args.package_only:
        ndk = args.ndk or os.environ.get("ANDROID_NDK_HOME") or os.environ.get("ANDROID_NDK_LATEST_HOME")
        if not ndk:
            parser.error("provide --ndk, ANDROID_NDK_HOME, or ANDROID_NDK_LATEST_HOME")
        build(args.target, compiler, Path(ndk).resolve())
    package(args.target, args.output, abi, machine, elf_class, target_dir)


if __name__ == "__main__":
    main()
