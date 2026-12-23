#!/usr/bin/env python3
"""Package the four built Android Light executables in an offline preview APK."""

import argparse
import base64
import hashlib
import io
import os
from pathlib import Path
import platform
import runpy
import shutil
import subprocess
import tarfile
import tempfile
import urllib.request
from zipfile import ZIP_DEFLATED, ZipFile


ROOT = Path(__file__).resolve().parent.parent
SOURCE = ROOT / "packaging/android"
TOOLS = runpy.run_path(str(ROOT / "ci/package-android.py"))
DEPENDENCIES = (
    (
        "https://registry.npmjs.org/@xterm/xterm/-/xterm-5.5.0.tgz",
        "hqJHYaQb5OptNunnyAnkHyM8aCjZ1MEIDTQu1iIbbTD/xops91NB5yq1ZK/dC2JDbVWtF23zUtl9JE2NqwT87A==",
        {"lib/xterm.js": "xterm.js", "css/xterm.css": "xterm.css", "LICENSE": "xterm-LICENSE"},
    ),
    (
        "https://registry.npmjs.org/@xterm/addon-fit/-/addon-fit-0.10.0.tgz",
        "UFYkDm4HUahf2lnEyHvio51TNGiLK66mqP2JoATy7hRZeXaGMRDr00JiSF7m63vR5WKATF605yEggJKsw0JpMQ==",
        {"lib/addon-fit.js": "addon-fit.js", "LICENSE": "addon-fit-LICENSE"},
    ),
)
ESBUILD_VERSION = "0.25.12"
ESBUILD_INTEGRITY = {
    "win32-x64": "alJC0uCZpTFrSL0CCDjcgleBXPnCrEAhTBILpeAp7M/OFgoqtAetfBzX0xM00MUsVVPpVjlPuMbREqnZCXaTnA==",
    "win32-arm64": "rMmLrur64A7+DKlnSuwqUdRKyd3UE7oPJZmnljqEptesKM8wx9J8gx5u0+9Pq0fQQW8vqeKebwNXdfOyP+8Bsg==",
    "linux-x64": "uqZMTLr/zR/ed4jIGnwSLkaHmPjOjJvnm6TVVitAa08SLS9Z0VM8wIRx7gWbJB5/J54YuIMInDquWyYvQLZkgw==",
    "darwin-x64": "HQ9ka4Kx21qHXwtlTUVbKJOAnmG1ipXhdWTmNXiPzPfWKpXqASVcWdnf2bnL73wgjNrFXAa3yYvBSd9pzfEIpA==",
    "darwin-arm64": "N3zl+lxHCifgIlcMUP5016ESkeQjLj/959RxxNYIthIg+CQHInujFuXeWbWMgnTo4cp5XVHqFPmpyu9J65C1Yg==",
}


def verified_archive(url, digest):
    with urllib.request.urlopen(url, timeout=45) as response:
        payload = response.read()
    if hashlib.sha512(payload).digest() != base64.b64decode(digest):
        raise RuntimeError(f"Integrity mismatch for {url}")
    return tarfile.open(fileobj=io.BytesIO(payload), mode="r:gz")


def lower_terminal_assets(destination):
    system = {"Windows": "win32", "Linux": "linux", "Darwin": "darwin"}[platform.system()]
    machine = platform.machine().lower()
    arch = {"amd64": "x64", "x86_64": "x64", "aarch64": "arm64", "arm64": "arm64"}.get(machine)
    build = f"{system}-{arch}"
    digest = ESBUILD_INTEGRITY.get(build)
    if not digest:
        raise RuntimeError(f"No verified esbuild binary for {platform.system()} {machine}")

    url = f"https://registry.npmjs.org/@esbuild/{build}/-/{build}-{ESBUILD_VERSION}.tgz"
    executable = destination.parent / ("esbuild.exe" if system == "win32" else "esbuild")
    member = "package/esbuild.exe" if system == "win32" else "package/bin/esbuild"
    with verified_archive(url, digest) as archive, archive.extractfile(member) as data:
        executable.write_bytes(data.read())
    executable.chmod(0o755)

    for name in ("xterm.js", "addon-fit.js"):
        asset = destination / name
        source = destination.parent / name
        asset.rename(source)
        if name == "xterm.js":
            # The pinned xterm accessibility key handler uses Unicode category Cc.
            # Chromium 52 cannot evaluate property escapes, including in RegExp().
            data = source.read_bytes()
            control = rb"/\p{Control}/u"
            if data.count(control) != 1:
                raise RuntimeError("Expected one Unicode Control expression in the pinned xterm bundle")
            source.write_bytes(data.replace(control, rb"/[\x00-\x1f\x7f-\x9f]/"))
        run(executable, source, "--target=chrome52", "--define:globalThis=window", f"--outfile={asset}")


def add_assets(destination):
    destination.mkdir()
    for name in ("terminal.html", "terminal.css", "terminal.js", "webview-compat.js"):
        shutil.copyfile(SOURCE / name, destination / name)
    shutil.copyfile(ROOT / "LICENSE.md", destination / "LICENSE.md")
    for url, digest, members in DEPENDENCIES:
        with verified_archive(url, digest) as archive:
            for source, target in members.items():
                with archive.extractfile(f"package/{source}") as data:
                    (destination / target).write_bytes(data.read())
    lower_terminal_assets(destination)


def run(*command, env=None):
    subprocess.run([str(part) for part in command], cwd=ROOT, env=env, check=True)


def pack(args):
    env = dict(os.environ, JAVA_HOME=str(args.jdk))
    env["PATH"] = f"{args.jdk / 'bin'}{os.pathsep}{env.get('PATH', '')}"
    windows = platform.system() == "Windows"
    exe = ".exe" if windows else ""
    batch = ".bat" if windows else ""
    android_jar = args.platform / "android.jar"
    sdk = args.build_tools
    java = args.jdk / "bin"
    ndk = args.ndk / "toolchains/llvm/prebuilt" / TOOLS["HOSTS"][platform.system()] / "bin"
    target_dir = ROOT / os.environ.get("CARGO_TARGET_DIR", "target")
    args.output.mkdir(parents=True, exist_ok=True)
    args.key.parent.mkdir(parents=True, exist_ok=True)
    password = "pass:android"  # This local test key has no production signing authority.
    if not args.key.is_file():
        run(java / f"keytool{exe}", "-genkeypair", "-keystore", args.key, "-storepass", "android",
            "-keypass", "android", "-alias", "lightpreview", "-keyalg", "RSA", "-keysize", 2048,
            "-validity", 10000, "-dname", "CN=Light Engine Preview")

    with tempfile.TemporaryDirectory(prefix="light-apk-", dir=target_dir) as temporary:
        stage = Path(temporary)
        assets = stage / "assets"
        classes = stage / "classes"
        classes.mkdir()
        add_assets(assets)
        run(java / f"javac{exe}", "--release", 11, "-classpath", android_jar, "-d", classes,
            SOURCE / "LightActivity.java")
        dex = stage / "dex"
        dex.mkdir()
        run(sdk / f"d8{batch}", "--min-api", 24, "--lib", android_jar, "--output", dex,
            *sorted(classes.rglob("*.class")), env=env)
        unaligned = stage / "unaligned.apk"
        run(sdk / f"aapt2{exe}", "link", "-o", unaligned, "--manifest", SOURCE / "AndroidManifest.xml",
            "-I", android_jar, "-A", assets)
        with ZipFile(unaligned, "a", compression=ZIP_DEFLATED) as archive:
            archive.write(dex / "classes.dex", "classes.dex")
            for target, (abi, compiler, machine, elf_class) in TOOLS["TARGETS"].items():
                executable = target_dir / target / "release/light"
                TOOLS["validate_elf"](executable, machine, elf_class)
                bridge = stage / f"{abi}-liblight_pty.so"
                run(ndk / f"clang{exe}", f"--target={compiler}24", "-shared", "-fPIC", "-O2",
                    "-Wall", "-Wextra", "-Werror", "-o", bridge, SOURCE / "light_pty.c")
                archive.write(bridge, f"lib/{abi}/liblight_pty.so")
                archive.write(executable, f"lib/{abi}/liblight_exec.so")

        aligned = stage / "aligned.apk"
        signed = stage / "light-android-preview.apk"
        run(sdk / f"zipalign{exe}", "-P", 16, "-f", 4, unaligned, aligned)
        run(sdk / f"apksigner{batch}", "sign", "--ks", args.key, "--ks-pass", password,
            "--ks-key-alias", "lightpreview", "--key-pass", password, "--out", signed, aligned, env=env)
        run(sdk / f"apksigner{batch}", "verify", "--verbose", signed, env=env)
        destination = args.output / signed.name
        signed.replace(destination)
        print(destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("ndk", "platform", "build-tools", "jdk"):
        parser.add_argument(f"--{name}", type=lambda path: Path(path).resolve(), required=True)
    parser.add_argument("--output", type=lambda path: Path(path).resolve(), default=ROOT / "target/light-release")
    parser.add_argument("--key", type=lambda path: Path(path).resolve(), default=ROOT / "target/light-android-preview.jks")
    pack(parser.parse_args())


if __name__ == "__main__":
    main()
