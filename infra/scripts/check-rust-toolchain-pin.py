#!/usr/bin/env python3
"""Guard: the Rust toolchain baked into the ARC runner image matches what CI asks for.

The runner image (infra/helm/arc/runner-image/Dockerfile) carries one pinned Rust
toolchain with a fixed set of components and targets, and the composite action
.github/actions/setup-rust copies it into each job instead of downloading it. Nothing
fails when the two drift apart: the action quietly falls back to installing, and CI
gets slow again with every job still green. That is the failure this guard exists to
make loud:

  1. the Dockerfile's RUST_TOOLCHAIN equals the action's default `toolchain`;
  2. every LITERAL `components:` / `targets:` a workflow passes to setup-rust is
     in the image; the `targets` of the clippy/test matrices come from
     .github/ci-scope.json and are checked there (any other expression cannot be
     checked here and is skipped);
  3. release.yml and promote.yml never use the baked toolchain: what ships is built
     with a toolchain the job installs itself (`baked-toolchain: 'false'`);
  4. the two install steps of the action only run when the baked toolchain was not
     used, and the action and the Dockerfile agree on where the toolchain lives.

A workflow that pins another `toolchain:` still works (the action installs it); it is
reported as a notice, not an error, because it is slower rather than wrong.

Stdlib only: the ARC runner image ships no PyYAML.
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DOCKERFILE = ROOT / "infra" / "helm" / "arc" / "runner-image" / "Dockerfile"
ACTION = ROOT / ".github" / "actions" / "setup-rust" / "action.yml"
SCRIPT = ROOT / ".github" / "actions" / "setup-rust" / "use-baked-toolchain.sh"
WORKFLOWS = ROOT / ".github" / "workflows"
SCOPE = ROOT / ".github" / "ci-scope.json"

# Workflows that build what is shipped: they never take the toolchain from the image.
RELEASE_WORKFLOWS = ("release.yml", "promote.yml")
# `x86_64-unknown-linux-gnu` is the host triple: every toolchain has it.
HOST_TARGET = "x86_64-unknown-linux-gnu"
BAKED_HOME = "/opt/rust-toolchain"

USES_RE = re.compile(r"^(?P<indent>\s*(?:-\s+)?)uses:\s*\./\.github/actions/setup-rust\s*(?:#.*)?$")


def words(value: str) -> list[str]:
    return [w for w in re.split(r"[,\s]+", value.strip()) if w]


def unquote(value: str) -> str:
    value = value.split(" #", 1)[0].strip()
    if len(value) >= 2 and value[0] == value[-1] and value[0] in "'\"":
        return value[1:-1]
    return value


def dockerfile_args(text: str) -> dict[str, str]:
    args: dict[str, str] = {}
    for match in re.finditer(r"^ARG\s+([A-Z0-9_]+)=(.*)$", text, re.M):
        args[match.group(1)] = unquote(match.group(2))
    return args


def action_default(text: str, name: str) -> str | None:
    """`default:` of the input `name` in the action's `inputs:` block."""
    block = re.search(rf"^  {re.escape(name)}:\n((?:    .*\n|\n)+?)(?=  \S|\S|\Z)", text, re.M)
    if not block:
        return None
    default = re.search(r"^    default:\s*(.*)$", block.group(1), re.M)
    return unquote(default.group(1)) if default else None


def setup_rust_uses(text: str) -> list[tuple[int, dict[str, str]]]:
    """Every `uses: ./.github/actions/setup-rust` with its literal `with:` values."""
    lines = text.splitlines()
    found: list[tuple[int, dict[str, str]]] = []
    for number, line in enumerate(lines):
        match = USES_RE.match(line)
        if not match:
            continue
        key_col = len(match.group("indent"))
        values: dict[str, str] = {}
        i = number + 1
        # `with:` sits at the same column as `uses:` (the `- ` prefix is not part of it).
        while i < len(lines) and (not lines[i].strip() or lines[i].lstrip().startswith("#")):
            i += 1
        if i < len(lines) and re.match(rf"^ {{{key_col}}}with:\s*$", lines[i]):
            i += 1
            while i < len(lines):
                raw = lines[i]
                if not raw.strip() or raw.lstrip().startswith("#"):
                    i += 1
                    continue
                if len(raw) - len(raw.lstrip()) <= key_col:
                    break
                entry = re.match(r"^\s+([A-Za-z0-9_-]+):\s*(.*)$", raw)
                if entry:
                    values[entry.group(1)] = unquote(entry.group(2))
                i += 1
        found.append((number + 1, values))
    return found


def step_block(action_text: str, step_name: str) -> str:
    """Text of one step of the composite action (from its `- name:` to the next step)."""
    match = re.search(rf"^    - name: {re.escape(step_name)}\n((?:(?!    - name:).*\n?)*)", action_text, re.M)
    return match.group(1) if match else ""


def scope_targets(node) -> set[str]:
    """Every `targets` string anywhere in .github/ci-scope.json (it feeds `matrix.targets`)."""
    found: set[str] = set()
    if isinstance(node, dict):
        for key, value in node.items():
            if key == "targets" and isinstance(value, str):
                found.update(words(value))
            else:
                found |= scope_targets(value)
    elif isinstance(node, list):
        for item in node:
            found |= scope_targets(item)
    return found


def check(dockerfile: str, action: str, script: str, workflows: dict[str, str],
          scope: dict | None = None) -> tuple[list[str], list[str]]:
    problems: list[str] = []
    notices: list[str] = []

    args = dockerfile_args(dockerfile)
    pinned = args.get("RUST_TOOLCHAIN")
    components = set(words(args.get("RUST_COMPONENTS", "")))
    targets = set(words(args.get("RUST_TARGETS", ""))) | {HOST_TARGET}

    if not pinned:
        problems.append("::error file=infra/helm/arc/runner-image/Dockerfile::no `ARG RUST_TOOLCHAIN=` — the runner image carries no pinned toolchain.")
    default = action_default(action, "toolchain")
    if pinned and default != pinned:
        problems.append(
            f"::error file=.github/actions/setup-rust/action.yml::the action's default toolchain is {default!r} but the runner image "
            f"bakes {pinned!r}. Every job would fall back to downloading the toolchain (green, but slow again). Bump both together."
        )

    baked_default = action_default(action, "baked-toolchain")
    if baked_default != "true":
        problems.append(
            f"::error file=.github/actions/setup-rust/action.yml::`baked-toolchain` must default to 'true' (found {baked_default!r}); "
            "otherwise CI jobs stop using the toolchain in the image and nobody notices."
        )

    if f"> {BAKED_HOME}/MANIFEST" not in dockerfile or f'{BAKED_HOME}' not in script:
        problems.append(
            f"::error file=infra/helm/arc/runner-image/Dockerfile::the Dockerfile must write {BAKED_HOME}/MANIFEST and "
            "use-baked-toolchain.sh must read the same location."
        )
    if "baked-toolchain" not in action or "use-baked-toolchain.sh" not in action:
        problems.append("::error file=.github/actions/setup-rust/action.yml::the action does not call use-baked-toolchain.sh.")

    for name in ("Ensure rustup binary is available (self-hosted resilience)", "Install Rust toolchain"):
        block = step_block(action, name)
        if "steps.baked.outputs.used != 'true'" not in block:
            problems.append(
                f"::error file=.github/actions/setup-rust/action.yml::step `{name}` is not conditioned on "
                "`steps.baked.outputs.used != 'true'`: it would download the toolchain even when the image already has it."
            )

    missing_matrix = sorted(scope_targets(scope or {}) - targets)
    if missing_matrix:
        problems.append(
            f"::error file=.github/ci-scope.json::the CI matrices ask for target(s) {', '.join(missing_matrix)} that the runner image "
            f"does not bake ({', '.join(sorted(targets))}). Add them to RUST_TARGETS in the Dockerfile (and bump the image tag)."
        )

    for workflow, text in sorted(workflows.items()):
        for line, with_values in setup_rust_uses(text):
            where = f".github/workflows/{workflow}:{line}"
            if workflow in RELEASE_WORKFLOWS and with_values.get("baked-toolchain") != "false":
                problems.append(
                    f"::error file=.github/workflows/{workflow},line={line}::{where} builds what ships but does not set "
                    "`baked-toolchain: 'false'`. A release must install its own toolchain, not take one from the runner image."
                )
            toolchain = with_values.get("toolchain")
            if toolchain and "${{" not in toolchain and pinned and toolchain != pinned:
                notices.append(f"{where} pins toolchain {toolchain}, the image bakes {pinned}: that job installs it (slower, correct).")
            for kind, wanted, baked in (
                ("components", with_values.get("components", ""), components),
                ("targets", with_values.get("targets", ""), targets),
            ):
                if "${{" in wanted:
                    notices.append(f"{where} passes {kind} as an expression; not checked against the image.")
                    continue
                missing = [w for w in words(wanted) if w not in baked]
                if missing and not (toolchain and pinned and toolchain != pinned):
                    problems.append(
                        f"::error file=.github/workflows/{workflow},line={line}::{where} asks for {kind} {', '.join(missing)} that the runner "
                        f"image does not bake ({', '.join(sorted(baked)) or 'none'}). Add it to RUST_{kind.upper()} in the Dockerfile "
                        "(and bump the image tag), or the job installs it on every run."
                    )

    return problems, notices


def load_workflows() -> dict[str, str]:
    return {p.name: p.read_text(encoding="utf-8") for p in sorted(WORKFLOWS.glob("*.yml"))}


def main() -> int:
    problems, notices = check(
        DOCKERFILE.read_text(encoding="utf-8"),
        ACTION.read_text(encoding="utf-8"),
        SCRIPT.read_text(encoding="utf-8"),
        load_workflows(),
        json.loads(SCOPE.read_text(encoding="utf-8")),
    )
    for notice in notices:
        print(f"::notice::{notice}")
    for problem in problems:
        print(problem)
    if problems:
        return 1
    print("The runner image toolchain matches the setup-rust action and every workflow that uses it.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
