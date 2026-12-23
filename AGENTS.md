# Light agent instructions

Preserve the existing Cargo workspace and component boundaries. The kernel in
`src/` and its mathematical design belong to the user; do not modify them without
an explicit task authorizing kernel changes.

**The Light API is the UI boundary.** Every UI and UX surface consumes only
public client contracts from `light_contracts`. Keep provider construction
in the host composition root, and keep provider and runtime implementations
out of views, input handlers, and application state. Maintain a default-on
development mock feature so the product can be prototyped without a kernel.
Follow the [API and execution architecture](docs/API_ARCHITECTURE.md) for
the Tokio worker, host capability, and migration requirements.

Use the [laboratory guide](docs/TUI_LABORATORY.md) for product handoffs.
Consult local project notes and the research source index when available.
Check the source and tests before promoting a design proposal to an
implementation claim.
Explain consequential Rust ownership and control flow in reviews. Use measured
performance and numerical evidence when evaluating optimization claims.

For work with independent parts, distribute useful tasks across the available
team. Claude leads product design and engineering candidates, GPT handles research and reviews,
and local Llama workers handle named operational checks and evidence summaries.
Codex coordinates assignments and verifies results against command output.
Use real start, completion, and failure events when reporting worker activity.

Work as a teammate in conversation. For meaningful product or architectural
choices, explain your recommendation, the tradeoff, and any disagreement in
plain language. Invite Leon to steer while continuing on agreed, reversible
work. Carry his response into the implementation and review the result together.

After every major design iteration, record a short video screen grab of the
running Light experience and share it inline in the current chat. Show the
changed interaction from the user's point of view. Include the capture in the
review handoff and report any capture or playback limitation explicitly.

Keep development orchestration in `infra/agents`. The engine, lab, web host,
CI/CD, and studio must not depend on the orchestration runtime. Do not create
placeholder components or reorganize the repository to match a roadmap.

Follow CONTRIBUTING.md. Run checks relevant to changed behavior and report their
actual exit status. Distinguish mock data, proposed benchmarks, and measured
scientific evidence. Never report an agent's assertion as an executed test.

Role assignment: the current Codex chat coordinates and reviews work; Claude
Code is lead product designer and software engineer; GPT through Codex CLI handles research;
three local Llama workers handle system operations, including OS/service tasks.
Use official CLI subscription logins. Never extract credentials or silently fall
back to API billing. The coordinator reviews code candidates before applying
them. Model output is not authority to execute arbitrary shell commands.

System operations use named adapters. Start/stop/restart Windows services only
when the user explicitly specifies the target and action. Do not auto-elevate,
alter unrelated services, publish, push, or deploy as a side effect of a local
task. Keep environment files and generated reports untracked.

