# Light agent instructions

Preserve the existing Cargo workspace and component boundaries. The kernel in
`src/` and its mathematical design belong to the user; do not modify them without
an explicit task authorizing kernel changes.

Keep development orchestration in `infra/agents`. The kernel, llm3, lab, website,
CI/CD, studio, and HIL must not depend on the orchestration runtime. Do not create
placeholder components or reorganize the repository to match a roadmap.

Follow CONTRIBUTING.md. Run checks relevant to changed behavior and report their
actual exit status. Distinguish mock data, proposed benchmarks, and measured
scientific evidence. Never report an agent's assertion as an executed test.

Use the existing official Codex ChatGPT login for local agent tasks. Do not read
credential files, configure API billing, publish, push, or deploy as a side effect
of a local task. Keep environment files and generated reports untracked.

