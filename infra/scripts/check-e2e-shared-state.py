#!/usr/bin/env python3
"""Specs that touch state shared across specs must live in the one project that runs alone.

With E2E_WORKERS above 1 the perlengkapan suite runs its specs on several workers at once, except the project
`perlengkapan-admin-bantuan`, which runs by itself in a later phase (tests/e2e/playwright.config.ts). A spec that
reads or changes something other specs also produce or change (the unread flags and count of a user's notification
inbox, the feature list of a role, counted audit rows) fails at random when it runs next to them: that is how
`inbox lists this user rows only` failed in the first parallel CI run, because the bell spec marked the
same seeded rows read on another worker.

This guard reads the specs and the config and fails when a spec matching one of the PATTERNS below is collected by
any project other than the exclusive one. It cannot prove a spec is isolated; it makes the next such spec say so
(by being moved) instead of being found by a flaky run. `--selftest` shows it catching a misplaced spec.

Usage: check-e2e-shared-state.py [--selftest]
"""
from __future__ import annotations

import fnmatch
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
E2E = ROOT / "antarmuka" / "perlengkapan" / "tests" / "e2e"
CONFIG = E2E / "playwright.config.ts"
EXCLUSIVE = "perlengkapan-admin-bantuan"

# What marks a spec as touching shared state. Each is a thing a second spec would also produce or change.
# Files of the exclusive project run on ONE worker, alphabetically. A file that marks shared rows read must sort AFTER
# the file that expects them unread: (must run first, must run later). The bell file failed the inbox file when it
# was still called notifikasi-bell.spec.ts ("bell" sorts before "inbox").
ORDER = [("notifikasi-inbox.spec.ts", "notifikasi-lonceng.spec.ts")]

PATTERNS = {
    r"Tandai semua dibaca": "marks every notification of a user read",
    r"unread-count": "counts a user's unread notifications, which every workflow spec raises",
    r"E2E Notifikasi": "asserts the read state of the seeded notification rows",
    r"notifikasi/[^`'\"]*\/read": "marks a notification read",
    r"\.(put|patch|delete)\(\s*[`'\"][^`'\"]*admin/rbac": "rewrites the feature list of a role",
    r"admin/audit\?": "counts audit rows, which any spec's writes add to",
}


def project_matches(config_text: str) -> dict[str, list[str]]:
    """project name -> its testMatch globs, read from the config text."""
    out: dict[str, list[str]] = {}
    for m in re.finditer(r"name:\s*'(?P<name>[^']+)'(?P<body>.*?)(?=\n    \{\n      name:|\n  \]\)|\Z)", config_text, re.S):
        tm = re.search(r"testMatch:\s*(\[(?P<list>.*?)\]|'(?P<one>[^']+)')", m.group("body"), re.S)
        if not tm:
            continue
        globs = re.findall(r"'([^']+)'", tm.group("list") or "") or [tm.group("one")]
        out[m.group("name")] = globs
    return out


def collecting_projects(spec: str, matches: dict[str, list[str]]) -> list[str]:
    return [p for p, globs in matches.items() if any(fnmatch.fnmatch(spec, g) or fnmatch.fnmatch("x/" + spec, g) for g in globs)]


def check(specs: dict[str, str], config_text: str) -> list[str]:
    matches = project_matches(config_text)
    problems: list[str] = []
    if EXCLUSIVE not in matches:
        return [f"::error file={CONFIG.relative_to(ROOT)}::the exclusive project `{EXCLUSIVE}` is not in the config"]
    for name, text in sorted(specs.items()):
        hit = [why for pat, why in PATTERNS.items() if re.search(pat, text)]
        if not hit:
            continue
        owners = collecting_projects(name, matches)
        if owners != [EXCLUSIVE]:
            problems.append(
                f"::error file=antarmuka/perlengkapan/tests/e2e/{name}::{name} {hit[0]} (shared state) but is collected by "
                f"{owners or 'no project'}; it must be collected only by `{EXCLUSIVE}`, the project that runs alone "
                "(playwright.config.ts)."
            )
    for first, later in ORDER:
        if first in specs and later in specs and not first < later:
            problems.append(
                f"::error file=antarmuka/perlengkapan/tests/e2e/{later}::{later} must run AFTER {first} (the exclusive "
                "project runs its files alphabetically on one worker) but sorts before it"
            )
        elif (first in specs) != (later in specs):
            problems.append(f"::error::the ordered pair {first} / {later} is incomplete: one of the two files is missing")
    return problems


def load_specs() -> dict[str, str]:
    return {p.name: p.read_text(encoding="utf-8") for p in sorted(E2E.glob("*.spec.ts"))}


def selftest(config_text: str) -> int:
    failures = 0
    base = {"a.spec.ts": "await expect(x).toBeVisible();\n"}

    def expect(description: str, specs: dict[str, str], cfg: str, needle: str) -> None:
        nonlocal failures
        found = check(specs, cfg)
        if any(needle in p for p in found):
            print(f"  ok   detects: {description}")
        else:
            print(f"  FAIL does not detect: {description}")
            failures += 1

    cfg = (
        "  projects: projectsOfPhase([\n    {\n      name: 'setup',\n      testMatch: '**/auth.setup.ts',\n    },\n"
        "    {\n      name: 'p-other',\n      testMatch: ['**/other.spec.ts'],\n    },\n"
        f"    {{\n      name: '{EXCLUSIVE}',\n      testMatch: [\n        '**/alone.spec.ts',\n      ],\n    }},\n  ]),\n"
    )
    ok = {**base, "alone.spec.ts": "click 'Tandai semua dibaca'", "other.spec.ts": "plain"}
    if check(ok, cfg):
        print("  FAIL the clean fixture is flagged")
        failures += 1
    else:
        print("  ok   accepts a shared-state spec that sits in the exclusive project")
    expect("a notification-reading spec outside the exclusive project", {**ok, "other.spec.ts": "GET /notifikasi/unread-count"}, cfg, "other.spec.ts")
    expect("a role-rewriting spec outside the exclusive project", {**ok, "other.spec.ts": "request.put(`${API}/admin/rbac/x`"}, cfg, "other.spec.ts")
    expect("a shared-state spec no project collects", {**ok, "lost.spec.ts": "E2E Notifikasi Satu"}, cfg, "no project")
    expect("a config without the exclusive project", ok, cfg.replace(EXCLUSIVE, "renamed"), "exclusive project")
    pair = {"notifikasi-inbox.spec.ts": "plain", "notifikasi-lonceng.spec.ts": "plain"}
    if check({**ok, **pair}, cfg.replace("'**/alone.spec.ts',", "'**/alone.spec.ts', '**/notifikasi-inbox.spec.ts', '**/notifikasi-lonceng.spec.ts',")):
        print("  FAIL the ordered pair in the right order is flagged")
        failures += 1
    else:
        print("  ok   accepts the inbox file sorting before the bell file")
    expect("the bell file sorting before the inbox file", {**ok, "notifikasi-bell.spec.ts": "plain", "notifikasi-inbox.spec.ts": "plain"}, cfg, "ordered pair")
    expect("one file of the ordered pair missing", {**ok, "notifikasi-inbox.spec.ts": "plain"}, cfg, "ordered pair")
    return failures


def main() -> int:
    config_text = CONFIG.read_text(encoding="utf-8")
    if "--selftest" in sys.argv:
        return 1 if selftest(config_text) else 0
    if selftest(config_text):
        return 1
    problems = check(load_specs(), config_text)
    for p in problems:
        print(p)
    if problems:
        return 1
    print(f"check-e2e-shared-state: every spec that touches shared state runs in `{EXCLUSIVE}`.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
