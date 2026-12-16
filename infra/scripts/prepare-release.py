#!/usr/bin/env python3
"""Prepare the next release candidate: choose vX.Y.Z-rcN and record it in the two values files.

The bump PR is mechanical, so it is generated: the only human decision is the base version
(`--version 0.1.8`) or which part to bump (`--bump patch|minor|major`). The pins file is NOT written
here — it needs the production deployment record and the registry, so the workflow runs
`release-plan.py pins --write` after this script.

Outputs `key=value` lines for `$GITHUB_OUTPUT`:

    version=0.1.8-rc1
    tag=v0.1.8-rc1
    target_tag=v0.1.8
    branch=release/v0.1.8-rc1

STDLIB ONLY: the ARC runner image ships neither PyYAML nor yq.
"""
from __future__ import annotations

import argparse
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
STAGING = ROOT / "infra" / "helm" / "simpel" / "values-staging.yaml"
PRODUCTION = ROOT / "infra" / "helm" / "simpel" / "values-production.yaml"

FINAL_RE = re.compile(r"^v(\d+)\.(\d+)\.(\d+)$")
RC_RE = re.compile(r"^v(\d+)\.(\d+)\.(\d+)-rc(\d+)$")
VERSION_RE = re.compile(r"^(\d+)\.(\d+)\.(\d+)$")
GLOBAL_RE = re.compile(r"^global:\s*(#.*)?$")
IMAGE_TAG_RE = re.compile(r"^(\s+imageTag:\s*)([^\s#]+)")


def fail(message: str) -> "NoReturn":
    print(f"prepare-release: {message}", file=sys.stderr)
    raise SystemExit(2)


def git_tags() -> list[str]:
    out = subprocess.run(["git", "tag", "-l"], check=True, capture_output=True, text=True).stdout
    return out.split()


def latest_final(tags: list[str]) -> str | None:
    finals = [(tuple(int(x) for x in m.groups()), t) for t in tags if (m := FINAL_RE.match(t))]
    return max(finals)[1] if finals else None


def bump_version(base: str, part: str) -> str:
    major, minor, patch = (int(x) for x in base.split("."))
    if part == "major":
        return f"{major + 1}.0.0"
    if part == "minor":
        return f"{major}.{minor + 1}.0"
    if part == "patch":
        return f"{major}.{minor}.{patch + 1}"
    raise ValueError(f"unknown bump: {part}")


def next_rc(tags: list[str], version: str) -> int:
    numbers = [
        int(m.group(4))
        for t in tags
        if (m := RC_RE.match(t)) and f"{m.group(1)}.{m.group(2)}.{m.group(3)}" == version
    ]
    return max(numbers) + 1 if numbers else 1


def set_global_image_tag(text: str, tag: str) -> tuple[str, bool]:
    """Replace only the first `imageTag:` inside the top-level `global:` block, keeping its comment."""
    lines = text.splitlines(keepends=True)
    in_global = False
    for i, line in enumerate(lines):
        if GLOBAL_RE.match(line):
            in_global = True
            continue
        if in_global and re.match(r"^\S", line) and not line.startswith("#"):
            return text, False
        if in_global and IMAGE_TAG_RE.match(line):
            lines[i] = IMAGE_TAG_RE.sub(lambda m: f"{m.group(1)}{tag}", line, count=1)
            return "".join(lines), True
    return text, False


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    src = ap.add_mutually_exclusive_group(required=True)
    src.add_argument("--version", help="base version to release, e.g. 0.1.8")
    src.add_argument("--bump", choices=["patch", "minor", "major"], help="bump the latest final tag")
    ap.add_argument("--rc", type=int, help="explicit rc number (default: the next one for this base)")
    ap.add_argument("--dry-run", action="store_true", help="print the plan without writing the values files")
    a = ap.parse_args(argv)

    tags = git_tags()
    latest = latest_final(tags)
    if a.version:
        if not VERSION_RE.match(a.version):
            fail(f"--version must be X.Y.Z (got {a.version!r})")
        version = a.version
        if latest is not None:
            newer = tuple(int(x) for x in version.split("."))
            existing = tuple(int(x) for x in latest[1:].split("."))
            if newer <= existing:
                fail(f"{version} is not newer than the latest final tag {latest}; use --bump or a newer version")
    else:
        if latest is None:
            fail("no final tag to bump; pass --version instead")
        version = bump_version(latest[1:], a.bump)

    rc = a.rc if a.rc is not None else next_rc(tags, version)
    if rc < 1:
        fail(f"--rc must be a positive integer (got {rc})")
    tag = f"v{version}-rc{rc}"
    target = f"v{version}"
    if tag in tags:
        fail(f"{tag} already exists; use a new --rc")

    for path, value in ((STAGING, tag), (PRODUCTION, target)):
        text = path.read_text(encoding="utf-8")
        updated, ok = set_global_image_tag(text, value)
        if not ok:
            fail(f"cannot find global.imageTag in {path}")
        if not a.dry_run:
            path.write_text(updated, encoding="utf-8")

    print(f"version={version}-rc{rc}")
    print(f"tag={tag}")
    print(f"target_tag={target}")
    print(f"branch=release/{tag}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
