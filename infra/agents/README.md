# Light agent workflow

Use the [API guide](../../docs/API_ARCHITECTURE.md) and the
[laboratory guide](../../docs/TUI_LABORATORY.md) when preparing tasks.
Check implementation claims against the current code and test results.

## Roles

| Role | Execution |
| --- | --- |
| Orchestrator | This Codex chat scopes tasks, dispatches runs, reviews results, and applies accepted diffs. It is not a background daemon. |
| Lead product designer and software engineer | Official Claude Code CLI with the saved Claude subscription. Leads interaction design, produces code candidates, and reviews executed evidence. |
| Research | GPT through the official Codex CLI and saved ChatGPT login. Current research commands use supplied repository context. |
| System operations | Three local Llama 3.2 workers: test operator, environment operator, service operator. |

Kernel and existing Rust/CI boundaries remain independent of this tooling.
Models receive no write tools. The coordinator applies code candidates after
review; automatic implementation/merge loops are not enabled. Local workers
interpret evidence from fixed command adapters; their text never becomes shell
code. Service administration uses explicit named targets outside the team check.

## Setup and usage

From the repository root in WSL or a Linux shell:

```sh
python3 -m venv infra/agents/.venv
infra/agents/.venv/bin/python -m pip install -r infra/agents/requirements.lock
infra/agents/.venv/bin/python -m unittest discover -s infra/agents/tests
infra/agents/.venv/bin/python infra/agents/run.py --team "Check agent-tooling readiness and produce an evidence-backed maintenance checklist."
```

Create the virtual environment with the Python for your host. Install the
official Claude Code and Codex CLIs on PATH and use their subscription login
flows in the environment where the runner executes. To run the local Llama
team, that environment also needs Ollama, the model, and working GPU access.

From the repository root in PowerShell:

```powershell
python -m venv infra/agents/.venv
infra/agents/.venv/Scripts/python.exe -m pip install -r infra/agents/requirements.lock
infra/agents/.venv/Scripts/python.exe -m unittest discover -s infra/agents/tests

# Three local workers -> deterministic validation -> Claude engineering review.
infra/agents/.venv/Scripts/python.exe infra/agents/run.py --team "Check agent-tooling readiness and produce an evidence-backed maintenance checklist."

# Engineering candidates: supply the necessary context in the task.
infra/agents/.venv/Scripts/python.exe infra/agents/run.py --role engineer "Propose a pure Python exit-code validation helper. Return code for coordinator review."

# Repository research through the existing Codex ChatGPT login.
infra/agents/.venv/Scripts/python.exe infra/agents/run.py --role research "Explain the workspace boundaries from the supplied files."

# Optional Codex review instead of Claude.
infra/agents/.venv/Scripts/python.exe infra/agents/run.py --team --reviewer codex "Review agent-tooling readiness."

# Read-only service query. start/stop/restart are explicit separate actions.
infra/agents/.venv/Scripts/python.exe infra/agents/run.py --service-action status --service Winmgmt "Inspect Windows management service status."
```

Claude discovery checks PATH and `~/.local/bin/claude.exe`. Authenticate with
`claude auth login` if needed. The adapter requires a claude.ai subscription,
uses safe/restricted mode with no tools or MCP servers, and does not use bare
mode (which does not use subscription login). API/provider override variables
are removed from child environments. Codex uses forced ChatGPT authentication.
Failures stop; there is no API fallback or automatic retry. Quotas still apply.

The team runner starts its own loopback Ollama server on port 11435 with three
slots, `llama3.2:latest`, and 8192 context tokens per worker. It verifies GPU
residency and slot count before work. The model must already be installed, with
sufficient free VRAM. It never stops models owned by the regular Ollama server.
An occupied port or existing `local-team.lock` fails instead of attaching to
another process. Its process tree is stopped in `finally`. Saved Ollama settings
are unchanged. After a host crash, inspect the lock PID and port before manually
removing an abandoned lock. Reports record the model digest for reproducibility.

## Evidence and limits

The team uses real LangGraph parallel nodes, a join, deterministic validation,
and one hosted engineering review. Executed checks are Python agent tests,
Python dependency compatibility, Git whitespace validation, and an OS-specific
read-only check. Windows queries Winmgmt. Linux reads the name of the process
running as PID 1, which can be the WSL init process or the container entrypoint.
These are tooling checks, not Rust/scientific validation.
The task text guides interpretation; it does not change the fixed check set.
The hosted reviewer receives these local check outputs and summaries. Local
inference itself does not use a hosted model API.

Every local response cites text present in its command evidence. Failed checks,
malformed/truncated responses, missing workers, failed reviews, changed files,
auth failures, and timeouts fail the run. A matching quotation does not prove
an entire summary: hosted review and coordinator inspection remain necessary.
Reports preserve raw evidence, worker timing, model placement, review, and file
comparison. The comparison covers tracked/unignored files, not ignored files
or paths outside the repository; it is not an OS sandbox.

Reports live in ignored `.runs/`. `evidence.py` originated as a Claude engineer
candidate, reviewed and regression-tested by the Codex coordinator. Native
Windows service changes may require elevation; the tool does not auto-elevate.
Service mutations are not part of the end-to-end readiness test.

## Phone and computer access

Use the ChatGPT app's Codex/Remote connection to this desktop, then continue the
same chat or select Light on that host. Pair under Settings > Connections >
Control this Mac or PC on supported desktop versions. The host must stay awake
and online. An ordinary cloud chat is not automatically attached to this local
runner. Ollama remains on loopback; phone pairing is separate from LangGraph.

Official references: [Claude CLI](https://code.claude.com/docs/en/cli-reference),
[programmatic mode](https://code.claude.com/docs/en/headless),
[Codex mobile](https://learn.chatgpt.com/docs/mobile).
