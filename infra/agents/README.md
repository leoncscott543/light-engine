# Local agent workflow

This first workflow is read-only: preflight -> one Codex worker -> verification.
It uses the official CLI's saved ChatGPT login, with no model-provider SDK.
Subscription limits still apply. Runs fail rather than falling back to API billing.

From the repository root in PowerShell:

```powershell
python -m venv infra/agents/.venv
infra/agents/.venv/Scripts/python.exe -m pip install -r infra/agents/requirements.lock
infra/agents/.venv/Scripts/python.exe -m unittest discover -s infra/agents/tests
infra/agents/.venv/Scripts/python.exe infra/agents/run.py "Describe the workspace boundaries and existing verification commands."
```

The CLI runs with an explicit read-only sandbox and ignores user configuration
while retaining saved authentication. No mutation mode or automatic retry exists.
Local JSON reports include CLI events, exit status, and a before/after comparison
of tracked and unignored file contents. Ignored files and external paths are not
covered by that comparison; it is evidence, not an independent OS sandbox.
The runner supplies Cargo manifests, README, contributor guidance, and CI as
context; the worker is instructed not to invoke tools. Tasks requiring other
files must report blocked. Success requires a completed turn, structured
`status: completed`, exit code zero, and unchanged files. This checks workflow
completion, not the scientific correctness of the generated summary.
Reports and the environment remain ignored. No credentials are written to reports.

Kernel, runtime, lab, future llm3, website, studio, HIL, and CI remain independent
of this development tool. Existing Rust CI is unchanged. Inspect failures before
retrying. Persistent checkpoint/resume and write workflows are future additions.
