"""Named local operations. Model text is never executed as shell code."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
SERVICE_ACTIONS = {"status": "Get-Service", "start": "Start-Service",
                   "stop": "Stop-Service", "restart": "Restart-Service"}


def service_command(action, name):
    if action not in SERVICE_ACTIONS or not isinstance(name, str) or not re.fullmatch(r"[A-Za-z0-9_.-]{1,128}", name):
        raise ValueError("Use a named action and one exact Windows service name")
    env = os.environ.copy()
    env["LIGHT_SERVICE_TARGET"] = name
    change = "" if action == "status" else SERVICE_ACTIONS[action] + " -Name $env:LIGHT_SERVICE_TARGET -ErrorAction Stop; "
    script = ("$ErrorActionPreference='Stop'; " + change +
              "Get-Service -Name $env:LIGHT_SERVICE_TARGET -ErrorAction Stop | "
              "Select-Object Name,@{Name='Status';Expression={$_.Status.ToString()}} | ConvertTo-Json -Compress")
    return ["pwsh", "-NoProfile", "-NonInteractive", "-Command", script], env


def service_action(action, name):
    args, env = service_command(action, name)
    result = subprocess.run(args, env=env, cwd=ROOT, capture_output=True, text=True,
                            encoding="utf-8", errors="replace", timeout=45)
    return {"action": action, "service": name, "exit_code": result.returncode,
            "stdout": result.stdout, "stderr": result.stderr}


def check(name):
    commands = {
        "agent_tests": [sys.executable, "-m", "unittest", "discover", "-s", "infra/agents/tests"],
        "dependencies": [sys.executable, "-m", "pip", "check"],
        "diff": ["git", "diff", "--check"],
    }
    if name == "service_status":
        if sys.platform != "linux":
            return service_action("status", "Winmgmt")
        # PID 1 is visible in both a WSL distro and a Linux container, even
        # when systemd is absent. Report only its name, never its arguments.
        commands[name] = ["cat", "/proc/1/comm"]
    if name not in commands:
        raise ValueError("Unknown system check")
    result = subprocess.run(commands[name], cwd=ROOT, capture_output=True, text=True,
                            encoding="utf-8", errors="replace", timeout=90)
    return {"command": commands[name], "exit_code": result.returncode,
            "stdout": result.stdout, "stderr": result.stderr}
