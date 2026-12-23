"""Guard the Light API seam while the current binary composition is extracted."""

import json
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
BOOTSTRAP_DEPS = {"light_bench", "light_runtime", "light_mock", "light_zenoh"}
TEST_FIXTURES = {"apps/tui/src/app.rs", "apps/tui/src/inspection.rs", "apps/tui/src/views/mod.rs"}
TEST_TAIL = re.compile(r"(?m)^#\[cfg\(test\)\]\s+(?:pub\(crate\)\s+)?mod (?:tests|testing)\s*\{")


def cargo(*args):
    return subprocess.check_output(["cargo", *args], cwd=ROOT, text=True, encoding="utf-8")


def check(packages):
    errors = []
    workspace = {pkg["name"] for pkg in packages}
    for pkg in packages:
        name = pkg["name"]
        path = Path(pkg["manifest_path"]).parent.relative_to(ROOT)
        production = [dep for dep in pkg["dependencies"] if dep["kind"] != "dev"]
        if name == "light_contracts":
            features = pkg["features"]
            if (any(dep["name"] != "serde" or not dep["optional"] for dep in production)
                    or features.get("default")
                    or (production and features.get("wire") != ["dep:serde"])):
                errors.append("light_contracts may only opt into serde with the wire feature")
        if name in {"light_engine", "light_mock"}:
            for dep in production:
                if dep["name"] in {"light_tui", "light_runtime", "ratatui", "crossterm", "tokio"}:
                    errors.append(f"{name} must not depend on {dep['name']}")
        if path.parts[:1] != ("apps",):
            continue
        if name == "light_tui":
            features = pkg["features"]
            if ("mock" not in features.get("default", [])
                    or "dep:light_mock" not in features.get("mock", [])
                    or not any(dep["name"] == "light_mock" and dep["optional"] for dep in production)):
                errors.append("light_tui must provide light_mock through the default-on optional mock feature")
        allowed = {"light_contracts"} | (BOOTSTRAP_DEPS if name == "light_tui" else set())
        for dep in production:
            dependency = dep["name"]
            if ((dependency in workspace and dependency not in allowed)
                    or dependency.split("-")[0] in {"arrow", "datafusion"}):
                errors.append(f"{name} depends directly on {dependency}")
        aliases = {dep["rename"] or dep["name"] for dep in pkg["dependencies"]
                   if dep["name"] in (workspace - {"light_contracts"})}
        names = aliases | BOOTSTRAP_DEPS | {"light_engine", "arrow", "datafusion"}
        forbidden = re.compile(r"\b(?:SimClient|ParticleSource)\b|\b(?:"
                               + "|".join(sorted(re.escape(n.replace("-", "_")) for n in names))
                               + r")\s*::")
        for file in (ROOT / path / "src").rglob("*.rs"):
            relative = file.relative_to(ROOT).as_posix()
            if relative in {"apps/tui/src/main.rs", "apps/tui/src/visual_review.rs"}:
                continue
            code = file.read_text(encoding="utf-8")
            if relative in TEST_FIXTURES:
                code = TEST_TAIL.split(code, maxsplit=1)[0]
            for line, text in enumerate(code.splitlines(), 1):
                if forbidden.search(text.split("//", 1)[0]):
                    errors.append(f"{relative}:{line} uses a concrete provider or its execution interface")
    return errors


def main():
    metadata = json.loads(cargo("metadata", "--locked", "--no-deps", "--format-version", "1"))
    errors = check(metadata["packages"])
    tree = cargo("tree", "--locked", "-p", "light_tui", "--no-default-features",
                 "-e", "normal", "--prefix", "none")
    if re.search(r"(?m)^light_mock\s", tree):
        errors.append("The production dependency graph still contains light_mock with defaults disabled")
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print("Light API boundary checks passed (current bootstrap and test fixtures excepted)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
