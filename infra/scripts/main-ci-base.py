#!/usr/bin/env python3
"""The commit a push to main must be diffed against: the newest main commit whose CI run SUCCEEDED.

Why: a push to main is scoped to the files it changed (infra/scripts/ci-scope.py). paths-filter diffs a push against
the push event's `before` commit, which is the previous push whether or not its CI finished. Now that a newer push
cancels the older main run, that is wrong: merge a portal change, merge a docs change before the portal tests end,
and the second run (docs only) skips the portal tests of the first. The replacement must cover everything since
the last run that completed green, so the diff is taken against THAT commit.

Only runs triggered by a PUSH count: a manual or scheduled run does not diff against a base, so its path-filter
flags describe only the latest commit and a green one does not prove the commits before it were validated.

Output (`base=<sha>` on GITHUB_OUTPUT, or on stdout): a commit that is an ancestor of HEAD, or an empty value when
there is none we can trust. An empty value means the caller scopes the run to everything (fails closed).

The decision lives in `pick_base` so a test can feed it runs and ancestry answers without a network.
Run the tests: python3 infra/scripts/test_main_ci_base.py
"""

from __future__ import annotations

import json
import os
import subprocess
import sys

WORKFLOW = "ci.yml"
HOW_MANY = 20


def pick_base(runs: list[dict], head: str, relation) -> str | None:
    """`runs`: completed successful runs of the CI workflow on main, newest first (dicts with `head_sha`).
    `relation(sha, head)`: how `sha` stands to `head`: "ahead" (sha is an ancestor of head), "identical",
    "behind", "diverged", or None when it could not be told. Only an ancestor that is strictly behind HEAD counts."""
    for run in runs:
        sha = run.get("head_sha") or ""
        if not sha or sha == head:
            continue
        if relation(sha, head) == "ahead":
            return sha
    return None


def _gh(path: str, token: str) -> str:
    out = subprocess.run(
        ["curl", "-fsSL", "-H", f"Authorization: Bearer {token}", "-H", "Accept: application/vnd.github+json",
         f"https://api.github.com/{path}"],
        capture_output=True, text=True, timeout=60,
    )
    if out.returncode != 0:
        raise RuntimeError(f"GitHub API {path}: {out.stderr.strip() or out.returncode}")
    return out.stdout


def main(argv: list[str] | None = None) -> int:
    repo = os.environ.get("GITHUB_REPOSITORY", "")
    head = os.environ.get("GITHUB_SHA", "")
    token = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN") or ""
    base = ""
    reason = ""
    if not (repo and head and token):
        reason = "repository, commit or token missing"
    else:
        try:
            runs = json.loads(
                _gh(f"repos/{repo}/actions/workflows/{WORKFLOW}/runs?branch=main&event=push&status=success&per_page={HOW_MANY}", token)
            )["workflow_runs"]

            def relation(sha: str, tip: str) -> str | None:
                try:
                    return json.loads(_gh(f"repos/{repo}/compare/{sha}...{tip}", token)).get("status")
                except (RuntimeError, ValueError):
                    return None

            base = pick_base(runs, head, relation) or ""
            if not base:
                reason = "no successful main run is an ancestor of this commit"
        except (RuntimeError, ValueError, KeyError) as e:
            reason = f"could not read the run history: {e}"
    line = f"base={base}"
    out = os.environ.get("GITHUB_OUTPUT")
    if out:
        with open(out, "a", encoding="utf-8") as fh:
            fh.write(line + "\n")
    print(line)
    if not base:
        print(f"main-ci-base: no trusted base ({reason}); the run is scoped to everything", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
