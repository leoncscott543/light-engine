"""One read-only Codex worker, deterministic Git verification, local evidence."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time
import uuid

ROOT = Path(__file__).resolve().parents[2]


def command(args, *, cwd=ROOT, timeout=30, input=None, env=None):
    return subprocess.run(args, cwd=cwd, input=input, text=True,
                          capture_output=True, timeout=timeout, env=env)


def fingerprint():
    """Hash tracked and unignored files, including uncommitted bootstrap files."""
    result = command(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"])
    if result.returncode:
        raise RuntimeError(result.stderr)
    files = {}
    for name in result.stdout.split("\0"):
        if name:
            path = ROOT / name
            files[name] = hashlib.sha256(path.read_bytes()).hexdigest() if path.is_file() else None
    return files


def preflight(state):
    result = command(["git", "rev-parse", "--show-toplevel"])
    if result.returncode or Path(result.stdout.strip()).resolve() != ROOT:
        raise RuntimeError("Runner must belong to the intended Git repository")
    executable = shutil.which("codex")
    if not executable:
        raise RuntimeError("Official Codex CLI is missing")
    env = os.environ.copy()
    # Never silently select a paid API credential inherited from the shell.
    for name in ("OPENAI_API_KEY", "CODEX_API_KEY", "CODEX_ACCESS_TOKEN",
                 "OPENAI_ACCESS_TOKEN", "OPENAI_BASE_URL"):
        env.pop(name, None)
    login = command([executable, "login", "status"], env=env)
    if login.returncode or "using ChatGPT" not in login.stdout + login.stderr:
        raise RuntimeError("A saved ChatGPT Codex login is required")
    return {"before": fingerprint(), "executable": executable, "env": env}


def worker(state):
    prompt = ("Read-only repository inspection. Do not edit files, install packages, "
              "run builds, access credentials or .env files, or use external services. "
              "Keep the kernel untouched. Report findings with file paths.\n\n" + state["task"])
    paths = [ROOT / "Cargo.toml", ROOT / "README.md", ROOT / "CONTRIBUTING.md",
             ROOT / ".github/workflows/CI.yml"]
    paths += sorted((ROOT / "apps").glob("*/Cargo.toml"))
    paths += sorted((ROOT / "crates").glob("*/Cargo.toml"))
    prompt += "\nUse only the supplied file context. Do not invoke tools. If context is insufficient, return status blocked.\n"
    for path in paths:
        prompt += f"\nFILE {path.relative_to(ROOT)}\n{path.read_text(encoding='utf-8')}\n"
    args = [state["executable"], "exec", "--ignore-user-config", "-c", 'forced_login_method="chatgpt"', "-C", str(ROOT),
            "--sandbox", "read-only", "--ephemeral", "--json",
            "--output-schema", str(Path(__file__).with_name("result.schema.json")), "-"]
    try:
        result = command(args, timeout=180, input=prompt, env=state["env"])
        return {"exit_code": result.returncode, "events": result.stdout,
                "stderr": result.stderr}
    except subprocess.TimeoutExpired:
        return {"exit_code": 124, "events": "", "stderr": "Timed out; inspect before retrying"}


def verify(state):
    after = fingerprint()
    changed = sorted(p for p in state["before"].keys() | after.keys()
                     if state["before"].get(p) != after.get(p))
    completed = False
    task_completed = False
    for line in state["events"].splitlines():
        try:
            event = json.loads(line)
            completed |= event.get("type") == "turn.completed"
            item = event.get("item", {})
            if event.get("type") == "item.completed" and item.get("type") == "agent_message":
                task_completed = json.loads(item.get("text", "{}")).get("status") == "completed"
        except (ValueError, AttributeError):
            pass
    return {"changed_files": changed,
            "passed": state["exit_code"] == 0 and completed and task_completed and not changed}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("task")
    args = parser.parse_args()
    os.environ["LANGSMITH_TRACING"] = "false"
    os.environ["LANGCHAIN_TRACING_V2"] = "false"
    from langgraph.graph import StateGraph, START, END
    graph = StateGraph(dict)
    # dict state uses replacement semantics; explicitly retain each node's state.
    for name, fn in (("preflight", preflight), ("worker", worker), ("verify", verify)):
        graph.add_node(name, lambda state, fn=fn: {**state, **fn(state)})
    graph.add_edge(START, "preflight")
    graph.add_edge("preflight", "worker")
    graph.add_edge("worker", "verify")
    graph.add_edge("verify", END)
    state = graph.compile().invoke({"task": args.task})
    report = {k: state[k] for k in ("task", "exit_code", "events", "stderr", "changed_files", "passed")}
    report["time_unix"] = time.time()
    dest = ROOT / "infra/agents/.runs" / (uuid.uuid4().hex + ".json")
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(json.dumps({"passed": state["passed"], "report": str(dest),
                      "changed_files": state["changed_files"]}))
    return 0 if state["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
