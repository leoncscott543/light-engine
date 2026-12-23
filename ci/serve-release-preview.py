"""Serve the Light web host and verified packages through one test URL."""

import argparse
import base64
import hmac
from html import escape
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import re
import shutil
from urllib.parse import urlsplit


PACKAGES = re.compile(r"light-[a-zA-Z0-9_.-]+\.(?:zip|tar\.gz|apk)(?:\.sha256)?")
LABELS = {
    "x86_64-pc-windows-msvc": "Windows 64-bit",
    "i686-pc-windows-msvc": "Windows 32-bit",
    "aarch64-pc-windows-msvc": "Windows on Arm",
    "aarch64-pc-windows-gnullvm": "Windows on Arm · Cross-built preview",
    "aarch64-apple-darwin": "macOS · Apple silicon",
    "x86_64-apple-darwin": "macOS · Intel",
    "x86_64-unknown-linux-gnu": "Linux · x86-64",
    "aarch64-unknown-linux-gnu": "Linux · Arm64",
    "i686-unknown-linux-gnu": "Linux · x86",
    "armv7-unknown-linux-gnueabihf": "Linux · Armv7",
    "riscv64gc-unknown-linux-gnu": "Linux · RISC-V 64",
    "android-arm64-v8a": "Android · Arm64",
    "android-armeabi-v7a": "Android · Armv7",
    "android-x86_64": "Android · x86-64",
    "android-x86": "Android · x86",
    "android-preview": "Android app · Preview APK",
}


class ReleasePreview(BaseHTTPRequestHandler):
    def do_GET(self):
        self.handle_preview()

    def do_HEAD(self):
        self.handle_preview()

    def do_POST(self):
        self.handle_preview()

    def handle_preview(self):
        supplied = self.headers.get("Authorization", "")
        if not hmac.compare_digest(supplied.encode(), self.server.authorization):
            self.send_response(401)
            self.send_header("WWW-Authenticate", 'Basic realm="Light deployment test"')
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        path = urlsplit(self.path).path
        if self.command in ("GET", "HEAD") and path.startswith("/downloads/"):
            self.download(path.removeprefix("/downloads/"))
        else:
            self.proxy()

    def start_response(self, status, content_type, size, filename=None):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(size))
        self.send_header("Cache-Control", "no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        if filename:
            self.send_header("Content-Disposition", f'attachment; filename="{filename}"')
        self.end_headers()

    def download(self, name):
        packages = self.server.packages
        if not name:
            links = []
            for package in sorted(packages.iterdir()):
                if not package.is_file() or not PACKAGES.fullmatch(package.name) or package.suffix == ".sha256":
                    continue
                target = package.name.removeprefix("light-")
                for suffix in (".zip", ".tar.gz", ".apk"):
                    target = target.removesuffix(suffix)
                label = LABELS.get(target, target)
                if target.startswith("oci-"):
                    label = f'OCI image · {LABELS.get(target[4:], target[4:])}'
                filename = escape(package.name)
                checksum = f'<a href="{filename}.sha256">SHA-256</a>' if (packages / f"{package.name}.sha256").is_file() else ""
                links.append(f'<li><a href="{filename}">{escape(label)}</a> {checksum}</li>')
            body = (
                '<!doctype html><html lang="en"><meta charset="utf-8">'
                '<meta name="viewport" content="width=device-width, initial-scale=1">'
                '<title>Light downloads</title>'
                '<style>body{background:#0b0e14;color:#f0f3f9;font:1rem/1.55 system-ui,sans-serif}'
                'main{max-width:42rem;margin:4rem auto;padding:0 1.25rem}a{color:#b1d6ff}'
                'li{padding:.45rem 0}li a+a{font-size:.8rem;margin-left:1rem}</style>'
                '<main><h1>Light downloads</h1><p><a href="/">Open Light in your browser</a></p>'
                '<p>Open the APK on Android to install the preview app. For archives, extract the package and follow its first-run instructions.</p><ul>'
                + "".join(links) + "</ul></main></html>"
            ).encode()
            self.start_response(200, "text/html; charset=utf-8", len(body))
            if self.command == "GET":
                self.wfile.write(body)
            return
        if not PACKAGES.fullmatch(name):
            self.send_error(404)
            return
        path = packages / name
        if not path.is_file() or path.is_symlink():
            self.send_error(404)
            return
        with path.open("rb") as stream:
            content_type = "application/vnd.android.package-archive" if path.suffix == ".apk" else "application/octet-stream"
            self.start_response(200, content_type, path.stat().st_size, name)
            if self.command == "GET":
                shutil.copyfileobj(stream, self.wfile)

    def proxy(self):
        try:
            length = int(self.headers.get("Content-Length", "0"))
        except ValueError:
            self.send_error(400)
            return
        if not 0 <= length <= 16384:
            self.send_error(413)
            return
        self.connection.settimeout(15)
        headers = {"Content-Type": self.headers.get("Content-Type", "application/json")}
        for name in ("Origin", "Sec-Fetch-Site", "X-Light-Preview", "X-Light-Session"):
            if name in self.headers:
                headers[name] = self.headers[name]
        conn = HTTPConnection("127.0.0.1", self.server.upstream, timeout=15)
        try:
            conn.request(self.command, self.path, body=self.rfile.read(length), headers=headers)
            response = conn.getresponse()
            body = response.read()
            self.send_response(response.status)
            for name, value in response.getheaders():
                if name.lower() in {
                    "content-type", "content-security-policy", "location", "set-cookie",
                    "referrer-policy", "x-content-type-options",
                }:
                    self.send_header(name, value)
            self.send_header("Cache-Control", "no-store")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            if self.command != "HEAD":
                self.wfile.write(body)
        except OSError:
            self.send_error(503, "Light is starting. Downloads are at /downloads/.")
        finally:
            conn.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8090)
    parser.add_argument("--upstream", type=int, default=8080)
    parser.add_argument("--packages", type=Path, required=True)
    parser.add_argument("--password-file", type=Path, required=True)
    args = parser.parse_args()
    password = args.password_file.read_text(encoding="utf-8").strip()
    if not password:
        parser.error("The deployment password must be set")
    with ThreadingHTTPServer(("127.0.0.1", args.port), ReleasePreview) as server:
        server.authorization = b"Basic " + base64.b64encode(f"light:{password}".encode())
        server.packages = args.packages.resolve(strict=True)
        server.upstream = args.upstream
        print(f"Light deployment preview listening on 127.0.0.1:{args.port}", flush=True)
        server.serve_forever()


if __name__ == "__main__":
    main()
