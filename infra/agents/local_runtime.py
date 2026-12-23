"""Own a loopback-only three-slot Ollama server for one Light run."""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import time
import urllib.request

ENDPOINT = "http://127.0.0.1:11435"
MODEL = "llama3.2:latest"


def api(path, data=None, *, endpoint=ENDPOINT, timeout=120):
    request = urllib.request.Request(endpoint + "/api/" + path,
        data=None if data is None else json.dumps(data).encode(),
        headers={"Content-Type": "application/json"})
    # Loopback calls must not inherit a proxy configuration.
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    with opener.open(request, timeout=timeout) as response:
        return json.load(response)


def stop_owned(server):
    if server.poll() is None:
        if os.name == "nt":
            subprocess.run(["taskkill", "/PID", str(server.pid), "/T", "/F"],
                           capture_output=True, timeout=15)
        else:
            server.terminate()
        server.wait(timeout=15)


@contextmanager
def managed_server(run_dir):
    executable = shutil.which("ollama")
    if not executable:
        raise RuntimeError("Ollama is not installed")
    lock = run_dir.parent / "local-team.lock"
    # Never stop or attach to a server owned by another run.
    with lock.open("x", encoding="utf-8") as handle:
        handle.write(str(os.getpid()))
    server = None
    log = None
    try:
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 11435))
        env = os.environ.copy()
        env.update(OLLAMA_HOST="127.0.0.1:11435", OLLAMA_NUM_PARALLEL="3",
                   OLLAMA_CONTEXT_LENGTH="8192", OLLAMA_NO_CLOUD="true")
        log_path = run_dir / "ollama.log"
        log = log_path.open("w", encoding="utf-8")
        server = subprocess.Popen([executable, "serve"], env=env, stdout=log, stderr=log,
            creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0)
        for _ in range(60):
            if server.poll() is not None:
                raise RuntimeError("Owned Ollama server exited during startup")
            try:
                api("version", timeout=1)
                break
            except OSError:
                time.sleep(.25)
        else:
            raise RuntimeError("Owned Ollama server did not become ready")
        api("generate", {"model": MODEL, "stream": False, "keep_alive": "10m",
                         "options": {"num_ctx": 8192}})
        models = api("ps").get("models", [])
        model = next((m for m in models if m["name"] == MODEL), None)
        if not model or model.get("size_vram", 0) < model.get("size", 1):
            raise RuntimeError("Three-worker model is not fully GPU-resident; release VRAM and retry")
        log.flush()
        if "n_slots = 3" not in log_path.read_text(encoding="utf-8", errors="replace"):
            raise RuntimeError("Could not verify three inference slots in Ollama log")
        yield {"model": model, "slots": 3, "context_per_worker": 8192, "endpoint": ENDPOINT}
    finally:
        try:
            if server is not None:
                stop_owned(server)
        finally:
            if log is not None:
                log.close()
            lock.unlink(missing_ok=True)
