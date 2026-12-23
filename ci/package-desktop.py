"""Package the already-built Light launcher for its native desktop OS."""

import argparse
import hashlib
from pathlib import Path
import plistlib
import shutil
from stat import S_IFREG
import tarfile
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo


ROOT = Path(__file__).resolve().parents[1]
WINDOWS = {f"{arch}-pc-windows-msvc" for arch in ("x86_64", "i686", "aarch64")}
WINDOWS.add("aarch64-pc-windows-gnullvm")
MACOS = {f"{arch}-apple-darwin" for arch in ("x86_64", "aarch64")}
LINUX = {
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "i686-unknown-linux-gnu",
    "armv7-unknown-linux-gnueabihf",
    "riscv64gc-unknown-linux-gnu",
}


def write(path, contents, executable=False):
    path.write_text(contents, encoding="utf-8", newline="\n")
    if executable:
        path.chmod(0o755)


def install_binary(binary, destination):
    shutil.copyfile(binary, destination)
    destination.chmod(0o755)


def mac_app(folder, binary):
    contents = folder / "Light.app" / "Contents"
    executables = contents / "MacOS"
    resources = contents / "Resources"
    executables.mkdir(parents=True)
    resources.mkdir()
    info = {
        "CFBundleIdentifier": "dev.lightengine.preview",
        "CFBundleDisplayName": "Light",
        "CFBundleName": "Light",
        "CFBundleExecutable": "LaunchLight",
        "CFBundlePackageType": "APPL",
        "CFBundleVersion": "1",
        "CFBundleShortVersionString": "0.1.0",
    }
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))
    install_binary(binary, resources / "light")
    write(
        executables / "LaunchLight",
        '#!/bin/sh\nexec /usr/bin/open -a Terminal "${0%/*}/../Resources/Light.command"\n',
        executable=True,
    )
    write(
        resources / "Light.command",
        '#!/bin/sh\nexec "${0%/*}/light" "$@"\n',
        executable=True,
    )


def linux_archive_permissions(entry):
    entry.mode = 0o755 if entry.isdir() or entry.name == "Light/light" else 0o644
    return entry


def write_desktop_zip(path, folder, preserve_posix_permissions):
    with ZipFile(path, "w", compression=ZIP_DEFLATED) as archive:
        for file in sorted(path for path in folder.rglob("*") if path.is_file()):
            relative_path = file.relative_to(folder.parent)
            if preserve_posix_permissions:
                mode = 0o755 if file.name in {"LaunchLight", "Light.command", "light"} else 0o644
                entry = ZipInfo.from_file(file, relative_path)
                entry.create_system = 3
                entry.external_attr = (S_IFREG | mode) << 16
                entry.compress_type = ZIP_DEFLATED
                with file.open("rb") as source, archive.open(entry, "w") as destination:
                    shutil.copyfileobj(source, destination)
            else:
                archive.write(file, relative_path)


def create_package(target, binary, output_dir):
    output_dir.mkdir(parents=True, exist_ok=True)
    label = f"light-{target}"
    with TemporaryDirectory(dir=output_dir) as temporary:
        folder = Path(temporary) / "Light"
        folder.mkdir()
        shutil.copyfile(ROOT / "LICENSE.md", folder / "LICENSE.md")
        if target in WINDOWS:
            install_binary(binary, folder / "Light.exe")
            how_to_open = "Extract this ZIP and double-click Light.exe."
        elif target in MACOS:
            mac_app(folder, binary)
            how_to_open = "Extract this ZIP and open Light.app. Light opens in Terminal."
        else:
            install_binary(binary, folder / "light")
            how_to_open = "Extract this archive, open a terminal in the Light folder, and run ./light."
        write(
            folder / "START-HERE.txt",
            f"Light Engine mock lab preview\n\n{how_to_open}\n\n"
            "The lab uses mock simulation data and synthetic workloads.\n"
            "Timings describe the preview only. No kernel or runtime baseline exists.\n\n"
            "Choose Let there be light to enter the lab.\n"
            "Press 4 for Benchmarks, then r to run the selected benchmark.\n"
            "Press q to quit.\n",
        )

        if target in LINUX:
            name = f"{label}.tar.gz"
            with tarfile.open(Path(temporary) / name, "w:gz") as archive:
                archive.add(folder, arcname="Light", filter=linux_archive_permissions)
        else:
            name = f"{label}.zip"
            write_desktop_zip(Path(temporary) / name, folder, target in MACOS)
        package = output_dir / name
        (Path(temporary) / name).replace(package)

    with package.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    write(output_dir / f"{name}.sha256", f"{digest}  {name}\n")
    return package


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", choices=sorted(WINDOWS | MACOS | LINUX), required=True)
    parser.add_argument("--bin-dir", type=Path, required=True)
    parser.add_argument("--output-dir", type=Path, required=True)
    args = parser.parse_args()
    executable = "light.exe" if args.target in WINDOWS else "light"
    binary = args.bin_dir / executable
    if not binary.is_file():
        parser.error(f"Missing release launcher {binary}")
    print(create_package(args.target, binary, args.output_dir))


if __name__ == "__main__":
    main()
