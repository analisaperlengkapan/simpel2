#!/usr/bin/env python3
"""Which crates the Rust autofixer's SEMANTIC fixers (`cargo fix`, `clippy --fix`) need to run on.

WHY THIS EXISTS
---------------
`cargo fix --workspace --all-targets --all-features` plus the same for clippy is a build
of the whole workspace: ~27 minutes on average, 44 at worst, on every pull request that
touches any Rust file. They can only rewrite the sources of the packages they are told to
fix, so a pull request that changes one crate has nothing for them to do in the others, and
a pull request that changes only the two frontend crates has nothing for them to do at all:
those crates are EXCLUDED from the semantic fixers (they are dual-cfg and `cargo fix` mangles
the half it does not evaluate; see autofix.yml), so the workspace build ran to fix nothing.

OUTPUT (one line, on stdout)
----------------------------
  workspace     fix everything (the old behaviour): a root-wide input changed, or a Rust file
                belongs to no crate we know. THE DIRECTION OF EVERY DOUBT IS "RUN IT".
  none          only excluded (frontend) crates changed: skip `cargo fix` and `clippy --fix`
  -p a -p b     only these crates changed

`cargo fmt --all` and the Cargo versioning normaliser are not scoped by this: they are cheap.

Input is a list of changed paths, one per line, on stdin (`--stdin`) or as arguments.
STDLIB ONLY: the ARC runner image ships no PyYAML.
"""

from __future__ import annotations

import importlib.util
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# Excluded from the semantic fixers in autofix.yml (`--exclude`). check-rust-job-gating.py
# holds this set equal to the workflow's own `--exclude` flags.
EXCLUDED_CRATES = frozenset({"perlengkapan-microfrontend", "portal-microfrontend"})

# Inputs that change what a fixer does to EVERY crate.
ROOT_WIDE = re.compile(
    r"^(Cargo\.lock|Cargo\.toml|rust-toolchain(\.toml)?|\.?rustfmt\.toml|\.?clippy\.toml|\.cargo/.*"
    r"|\.github/workflows/autofix\.yml|\.github/actions/setup-rust/.*"
    r"|infra/scripts/check-cargo-versioning\.py|infra/scripts/autofix-rust-scope\.py)$"
)
RUST_FILE = re.compile(r"(\.rs|(^|/)Cargo\.toml)$")


def load_graph() -> dict[str, dict]:
    spec = importlib.util.spec_from_file_location("ci_scope", ROOT / "infra" / "scripts" / "ci-scope.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)  # type: ignore[union-attr]
    return mod.load_workspace(ROOT)


def scope(paths: list[str], graph: dict[str, dict], excluded: frozenset[str] = EXCLUDED_CRATES) -> str:
    dirs = sorted(((info["dir"].rstrip("/"), name) for name, info in graph.items()), key=lambda t: -len(t[0]))
    crates: set[str] = set()
    for raw in paths:
        path = raw.strip().removeprefix("./")
        if not path:
            continue
        if ROOT_WIDE.match(path):
            return "workspace"
        if not RUST_FILE.search(path):
            continue
        owner = next((name for d, name in dirs if path == d or path.startswith(d + "/")), None)
        if owner is None:
            return "workspace"  # a Rust file no crate owns: do not guess
        if owner not in excluded:
            crates.add(owner)
    if not crates:
        return "none"
    return " ".join(f"-p {c}" for c in sorted(crates))


def self_test(graph: dict[str, dict]) -> int:
    fe = sorted(EXCLUDED_CRATES)
    lib_core_dir = graph["lib-core"]["dir"]
    perl_dir = graph["layanan-perlengkapan"]["dir"]
    portal_dir = graph["portal-microfrontend"]["dir"]
    cases = [
        ("a README only", ["README.md", "docs/a.md"], "none"),
        ("a frontend crate only", [f"{portal_dir}/src/app.rs"], "none"),
        ("both frontend crates and prose", [f"{portal_dir}/src/a.rs", "x.md"], "none"),
        ("one backend crate", [f"{perl_dir}/src/lib.rs"], "-p layanan-perlengkapan"),
        ("a backend crate manifest", [f"{perl_dir}/Cargo.toml"], "-p layanan-perlengkapan"),
        ("two crates", [f"{perl_dir}/src/a.rs", f"{lib_core_dir}/src/b.rs"], "-p layanan-perlengkapan -p lib-core"),
        ("a backend crate plus a frontend crate", [f"{perl_dir}/src/a.rs", f"{portal_dir}/src/a.rs"], "-p layanan-perlengkapan"),
        ("the lockfile", ["Cargo.lock"], "workspace"),
        ("the root manifest", ["Cargo.toml", f"{perl_dir}/src/a.rs"], "workspace"),
        ("the toolchain pin", ["rust-toolchain.toml"], "workspace"),
        ("clippy configuration", ["clippy.toml"], "workspace"),
        ("the autofix workflow itself", [".github/workflows/autofix.yml"], "workspace"),
        ("a Rust file no crate owns", ["scratch/orphan.rs"], "workspace"),
        ("an empty list", [], "none"),
    ]
    failures = 0
    for label, paths, want in cases:
        got = scope(paths, graph)
        if got != want:
            print(f"::error::autofix-rust-scope self-test FAILED: {label}: wanted `{want}`, got `{got}`")
            failures += 1
        else:
            print(f"  ok   {label}: {got}")
    # Mutants: the scoper must notice each of these mistakes.
    if scope([f"{portal_dir}/src/a.rs"], graph, excluded=frozenset()) == "none":
        print("::error::autofix-rust-scope self-test FAILED: an emptied exclusion set still returns `none`")
        failures += 1
    else:
        print("  ok   detects: the frontend exclusions are what make `none` possible")
    if fe != sorted(EXCLUDED_CRATES):
        failures += 1
    return failures


def main(argv: list[str]) -> int:
    graph = load_graph()
    if "--self-test" in argv:
        return 1 if self_test(graph) else 0
    paths = sys.stdin.read().splitlines() if "--stdin" in argv else [a for a in argv if not a.startswith("--")]
    print(scope(paths, graph))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
