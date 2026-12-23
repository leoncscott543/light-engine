"""Render the real Light iOS C ABI in a local browser for design review."""

import argparse
import ctypes as c
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
from urllib.parse import parse_qs, urlsplit


class LightHost:
    def __init__(self, library):
        self.library = c.CDLL(str(library.resolve(strict=True)))
        for name, args, result in (
            ("create", [], c.c_void_p),
            ("destroy", [c.c_void_p], None),
            ("screen", [c.c_void_p], c.c_uint8),
            ("frame", [c.c_void_p, c.c_uint16, c.c_uint16], c.c_void_p),
            ("string_free", [c.c_void_p], None),
            ("key", [c.c_void_p, c.c_char_p], c.c_bool),
            ("tap", [c.c_void_p, c.c_uint16, c.c_uint16], c.c_bool),
        ):
            function = getattr(self.library, f"light_ios_{name}")
            function.argtypes = args
            function.restype = result
            setattr(self, name, function)
        self.session = self.create()
        if not self.session:
            raise RuntimeError("Could not create the Light iOS host")

    def snapshot(self, columns, rows):
        raw = self.frame(self.session, columns, rows)
        if not raw:
            raise RuntimeError("The Light iOS host could not draw the frame")
        try:
            return json.loads(c.string_at(raw))
        finally:
            self.string_free(raw)


class PreviewHandler(BaseHTTPRequestHandler):
    def reply(self, content, content_type):
        self.send_response(200)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(content)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(content)

    def do_GET(self):
        target = urlsplit(self.path)
        if target.path == "/":
            self.reply(self.server.html, "text/html; charset=utf-8")
            return
        if target.path != "/frame":
            self.send_error(404)
            return
        try:
            query = parse_qs(target.query)
            columns = int(query["columns"][0])
            rows = int(query["rows"][0])
            if not (1 <= columns <= 240 and 1 <= rows <= 120):
                raise ValueError("unsupported grid dimensions")
        except (KeyError, ValueError):
            self.send_error(400)
            return
        host = self.server.host
        result = host.snapshot(columns, rows)
        result["screen"] = host.screen(host.session)
        self.reply(json.dumps(result, separators=(",", ":")).encode(), "application/json")

    def do_POST(self):
        if self.path != "/input":
            self.send_error(404)
            return
        if self.headers.get("Origin") != f"http://127.0.0.1:{self.server.server_port}":
            self.send_error(403)
            return
        host = self.server.host
        try:
            length = int(self.headers.get("Content-Length", "0"))
            if not 0 < length <= 512:
                raise ValueError("invalid input size")
            event = json.loads(self.rfile.read(length))
            if "key" in event:
                handled = host.key(host.session, event["key"].encode())
            else:
                column, row = event["column"], event["row"]
                if not 0 <= column < 240 or not 0 <= row < 120:
                    raise ValueError("outside grid")
                handled = host.tap(host.session, column, row)
        except (KeyError, TypeError, ValueError, AttributeError):
            self.send_error(400)
            return
        self.reply(json.dumps({"handled": handled}).encode(), "application/json")

    def log_request(self, code="-", size="-"):
        if str(code) != "200":
            super().log_request(code, size)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("library", type=Path)
    parser.add_argument("--port", type=int, default=18293)
    args = parser.parse_args()
    host = LightHost(args.library)
    try:
        with HTTPServer(("127.0.0.1", args.port), PreviewHandler) as server:
            server.host = host
            server.html = Path(__file__).with_name("design-preview.html").read_bytes()
            print(f"Light iOS design preview at http://127.0.0.1:{args.port}", flush=True)
            server.serve_forever()
    finally:
        host.destroy(host.session)


if __name__ == "__main__":
    main()
