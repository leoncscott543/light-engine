"""Official subscription CLI adapters. No token extraction or API fallback."""
from __future__ import annotations

import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
ROLE_PROVIDERS = {"orchestrator": "current Codex chat", "engineer": "Claude Code subscription",
                  "research": "Codex ChatGPT subscription", "system": "three local Llama workers"}
REVIEW_SCHEMA = {
    "type": "object", "additionalProperties": False,
    "properties": {"status": {"type": "string", "enum": ["approved", "changes_requested", "blocked"]},
                   "summary": {"type": "string"},
                   "issues": {"type": "array", "items": {"type": "string"}},
                   "deliverable": {"type": "string"}},
    "required": ["status", "summary", "issues", "deliverable"]}


def subscription_env():
    env = os.environ.copy()
    for key in list(env):
        if (key.startswith("ANTHROPIC_") or key.startswith("CLAUDE_CODE_USE_")
                or key.startswith("OPENAI_") or key.startswith("CODEX_WIF_")
                or key in {"CODEX_API_KEY", "CODEX_ACCESS_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN",
                           "CLAUDE_CODE_API_KEY_HELPER", "CLAUDE_CODE_SIMPLE"}):
            env.pop(key, None)
    return env


def executable(provider):
    found = shutil.which(provider)
    if not found and provider == "claude":
        path = Path.home() / ".local/bin/claude.exe"
        if path.is_file():
            found = str(path)
    if not found:
        raise RuntimeError(f"Official {provider} CLI not found")
    return found


def execute(args, *, prompt=None, timeout=240):
    """Bounded CLI call; terminate the owned process tree on timeout."""
    proc = subprocess.Popen(args, cwd=ROOT, env=subscription_env(), stdin=subprocess.PIPE,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            text=True, encoding="utf-8", errors="replace")
    try:
        out, err = proc.communicate(prompt, timeout=timeout)
    except subprocess.TimeoutExpired:
        if os.name == "nt":
            subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"],
                           capture_output=True, timeout=15)
        else:
            proc.kill()
        proc.communicate(timeout=15)
        raise RuntimeError("CLI timed out; no automatic retry")
    if proc.returncode:
        # Do not echo potentially credential-bearing diagnostics to reports.
        raise RuntimeError(f"{Path(args[0]).stem} exited with code {proc.returncode}; check login/quota")
    return out


def require_subscription(provider):
    exe = executable(provider)
    if provider == "claude":
        data = json.loads(execute([exe, "auth", "status"], timeout=30))
        if not data.get("loggedIn") or data.get("authMethod") != "claude.ai" or not data.get("subscriptionType"):
            raise RuntimeError("Claude subscription login required: claude auth login")
        return {"provider": provider, "auth": "claude.ai", "subscription": data["subscriptionType"]}
    # Codex prints login status to stderr, so capture both without logging it.
    result = subprocess.run([exe, "login", "status"], cwd=ROOT, env=subscription_env(),
                            capture_output=True, text=True, timeout=30)
    if result.returncode or "using ChatGPT" not in result.stdout + result.stderr:
        raise RuntimeError("Codex ChatGPT login required: codex login")
    return {"provider": provider, "auth": "ChatGPT"}


def invoke(provider, prompt, schema):
    auth = require_subscription(provider)
    exe = executable(provider)
    if provider == "claude":
        args = [exe, "-p", "--safe-mode", "--restricted", "--tools", "",
                "--strict-mcp-config", "--mcp-config", '{"mcpServers":{}}',
                "--no-session-persistence", "--output-format", "json",
                "--json-schema", json.dumps(schema),
                "--settings", '{"forceLoginMethod":"claudeai"}']
        envelope = json.loads(execute(args, prompt=prompt))
        if envelope.get("is_error") or envelope.get("subtype") != "success":
            raise RuntimeError("Claude did not complete successfully")
        result = envelope.get("structured_output")
    else:
        with tempfile.TemporaryDirectory(prefix="light-schema-") as temp:
            path = Path(temp) / "schema.json"
            path.write_text(json.dumps(schema), encoding="utf-8")
            args = [exe, "exec", "--ignore-user-config", "-c", 'forced_login_method="chatgpt"',
                    "-C", str(ROOT), "--sandbox", "read-only", "--ephemeral", "--json",
                    "--output-schema", str(path), "-"]
            events = [json.loads(line) for line in execute(args, prompt=prompt).splitlines() if line.strip()]
        if not any(e.get("type") == "turn.completed" for e in events):
            raise RuntimeError("Codex turn did not complete")
        messages = [e["item"]["text"] for e in events if e.get("type") == "item.completed"
                    and e.get("item", {}).get("type") == "agent_message"]
        result = json.loads(messages[-1]) if messages else None
    if not isinstance(result, dict):
        raise RuntimeError("Provider did not return structured output")
    # Validate beyond the provider's advertised schema enforcement.
    validate_result(result, schema)
    return {"auth": auth, "result": result}


def validate_result(value, schema):
    """Validate the object/array/string subset used by this runner's schemas."""
    kind = schema["type"]
    expected = {"object": dict, "array": list, "string": str}[kind]
    if not isinstance(value, expected):
        raise ValueError(f"Expected {kind}")
    if "enum" in schema and value not in schema["enum"]:
        raise ValueError("Unexpected enum value")
    if kind == "object":
        if not set(schema.get("required", [])) <= value.keys():
            raise ValueError("Missing result fields")
        if schema.get("additionalProperties") is False and not value.keys() <= schema["properties"].keys():
            raise ValueError("Unexpected result fields")
        for key, item in value.items():
            if key in schema["properties"]:
                validate_result(item, schema["properties"][key])
    elif kind == "array":
        for item in value:
            validate_result(item, schema["items"])
