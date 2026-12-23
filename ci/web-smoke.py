"""Exercise the browser preview's mock session and benchmark over HTTP."""

import argparse
import json
import subprocess
import time
from urllib.error import URLError
from urllib.request import Request, urlopen


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable")
    parser.add_argument("--port", default=18281, type=int)
    args = parser.parse_args()
    address = f"127.0.0.1:{args.port}"
    origin = f"http://{address}"
    headers = {"X-Light-Preview": "1"}

    def request(path, method="GET"):
        with urlopen(Request(origin + path, method=method, headers=headers), timeout=5) as response:
            return response.read()

    with subprocess.Popen([args.executable, "--bind", address]) as server:
        try:
            for _ in range(40):
                if server.poll() is not None:
                    raise RuntimeError("The Light web host exited before the smoke test")
                try:
                    health = json.loads(request("/healthz"))
                    break
                except URLError:
                    time.sleep(0.15)
            else:
                raise RuntimeError("The Light web host did not start")
            assert health["provider"] == "mock"
            assert b"Let there be light" in request("/")
            headers["X-Light-Session"] = json.loads(request("/api/session", "POST"))["session"]
            assert json.loads(request("/api/sim/step", "POST"))["accepted"]
            assert json.loads(request("/api/bench/0", "POST"))["accepted"]
            for _ in range(40):
                state = json.loads(request("/api/state"))
                simulation = state["simulation"] or {}
                particles = state["particles"] or {}
                benchmark = state["benchmark"]
                if simulation.get("tick", 0) > 0 and particles.get("rows") and benchmark["status"] == "complete":
                    assert len(benchmark["timings_us"]) == benchmark["summary"]["count"] > 0
                    print(f'Web smoke passed with a mock step, particle rows, and {benchmark["summary"]["count"]} benchmark samples')
                    return
                time.sleep(0.15)
            raise RuntimeError(f"Mock session did not complete: {state['error']}")
        finally:
            server.terminate()


if __name__ == "__main__":
    main()
