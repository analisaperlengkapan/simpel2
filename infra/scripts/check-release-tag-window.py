#!/usr/bin/env python3
"""Refuse a release candidate whose final tag can no longer be created.

`promote.yml` creates `vX.Y.Z` from an rc only while two things hold:

  * `vX.Y.Z` does not exist yet — the guard refuses a final tag that already
    points at another commit, so every rc of an already promoted version is
    dead on arrival;
  * no promotion of the same version is pending — approving it creates
    `vX.Y.Z`, and deploying a newer rc to staging first makes that approval
    refuse with "staging has moved on". Both promotions cannot happen, so one
    of them has to be dropped on purpose.

Both facts are one API read each, but they are only discovered today at
promote time: after the images were built, after staging was redeployed, and
after the owner approved. This script asks the same two questions at the two
earlier points where the answer still changes what you do:

  * `prepare-release.yml`, before the bump PR exists — no rc is cut for a
    version that can no longer be promoted (`--tag vX.Y.Z-rcN`);
  * `release.yml`, before the staging deploy — an rc does not silently
    supersede a promotion that is waiting for approval (`--pending-only`),
    and a version whose final tag already exists is refused before any image
    is built (`--final-only`).

The pending check ignores a promotion of the tag being released: re-running
the release of the same rc after its promotion was dispatched is consistent,
and `promote.yml` re-checks staging rather than trusting the older deploy.

Exit 0 when the window is open, 2 with a reason on stderr when it is not.

Usage:  check-release-tag-window.py --tag v0.1.8-rc2
        check-release-tag-window.py --tag v0.1.8-rc2 --final-only
        check-release-tag-window.py --tag v0.1.8-rc2 --pending-only
        check-release-tag-window.py --self-test
"""

from __future__ import annotations

import argparse
import contextlib
import io
import json
import os
import re
import sys
import urllib.error
import urllib.request

TAG_RE = re.compile(r"^v(\d+)\.(\d+)\.(\d+)(?:-rc(\d+))?$")
RC_BRANCH_RE = re.compile(r"^v(\d+\.\d+\.\d+)-rc\d+$")
PENDING_STATUSES = {"queued", "in_progress", "waiting", "requested", "pending"}
API = "https://api.github.com"


def fail(message: str) -> "NoReturn":
    print(f"REFUSED: {message}", file=sys.stderr)
    raise SystemExit(2)


class Api:
    """The two reads this gate needs, and nothing else."""

    def __init__(self, repo: str, token: str) -> None:
        self.repo = repo
        self.token = token

    def _get(self, path: str) -> tuple[int, object]:
        request = urllib.request.Request(
            f"{API}{path}",
            headers={
                "Authorization": f"Bearer {self.token}",
                "Accept": "application/vnd.github+json",
                "X-GitHub-Api-Version": "2022-11-28",
            },
        )
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                return response.status, json.loads(response.read() or b"null")
        except urllib.error.HTTPError as error:
            return error.code, None

    def tag_exists(self, tag: str) -> bool:
        status, _ = self._get(f"/repos/{self.repo}/git/ref/tags/{tag}")
        if status == 200:
            return True
        if status == 404:
            return False
        fail(f"cannot read tag {tag} (HTTP {status})")

    def pending_promotions(self, version: str) -> list[tuple[int, str]]:
        status, body = self._get(f"/repos/{self.repo}/actions/workflows/promote.yml/runs?per_page=50")
        if status != 200 or not isinstance(body, dict):
            fail(f"cannot list promote.yml runs (HTTP {status})")
        pending = []
        for run in body.get("workflow_runs", []):
            branch = run.get("head_branch") or ""
            match = RC_BRANCH_RE.fullmatch(branch)
            if run.get("status") in PENDING_STATUSES and match and match.group(1) == version:
                pending.append((int(run["id"]), branch))
        return pending


def evaluate(
    tag: str,
    api: Api,
    *,
    final_only: bool = False,
    pending_only: bool = False,
    own_run: int | None = None,
) -> tuple[str, str]:
    match = TAG_RE.fullmatch(tag)
    if match is None:
        fail(f"{tag!r} is not vX.Y.Z-rcN")
    if match.group(4) is None:
        fail(f"{tag} is not a release candidate (expected vX.Y.Z-rcN)")
    version = ".".join(match.group(i) for i in (1, 2, 3))
    final = f"v{version}"

    if not pending_only and api.tag_exists(final):
        fail(
            f"{final} already exists: promote created it, so a later rc of {version} can never pass "
            f"its guard. Release the next patch version instead (prepare-release.yml --bump patch)."
        )

    if not final_only:
        pending = [(run, branch) for run, branch in api.pending_promotions(version) if branch != tag and run != own_run]
        if pending:
            run, branch = pending[0]
            fail(
                f"the promotion of {branch} is waiting for approval (run {run}). Approving it creates "
                f"{final}, and deploying {tag} to staging first makes that approval refuse with "
                f"'staging has moved on'. Cancel run {run} or approve it, then release {tag}."
            )

    return version, final


class _FakeApi:
    def __init__(self, tags: set[str], pending: list[tuple[int, str]]) -> None:
        self.tags = tags
        self.pending = pending

    def tag_exists(self, tag: str) -> bool:
        return tag in self.tags

    def pending_promotions(self, version: str) -> list[tuple[int, str]]:
        matches = (RC_BRANCH_RE.fullmatch(branch) for _, branch in self.pending)
        return [(run, branch) for (run, branch), match in zip(self.pending, matches) if match and match.group(1) == version]


def _case(name: str, fn, expect_exit: int | None, needle: str = "") -> list[str]:
    stderr = io.StringIO()
    code = None
    try:
        with contextlib.redirect_stderr(stderr):
            fn()
    except SystemExit as exit_:
        code = exit_.code
    problems = []
    if code != expect_exit:
        problems.append(f"{name}: exit {code}, expected {expect_exit}")
    if needle and needle not in stderr.getvalue():
        problems.append(f"{name}: message lacks {needle!r} ({stderr.getvalue().strip()!r})")
    return problems


CASES = 8


def self_test() -> int:
    clean = _FakeApi(set(), [])
    promoted = _FakeApi({"v0.1.8"}, [])
    other_rc = _FakeApi(set(), [(11, "v0.1.8-rc1")])
    same_rc = _FakeApi(set(), [(12, "v0.1.8-rc2")])

    problems: list[str] = []
    problems += _case("clean window passes", lambda: evaluate("v0.1.8-rc2", clean), None)
    problems += _case(
        "promoted version refused",
        lambda: evaluate("v0.1.8-rc2", promoted),
        2,
        "already exists",
    )
    problems += _case(
        "pending promotion of another rc refused",
        lambda: evaluate("v0.1.8-rc2", other_rc),
        2,
        "waiting for approval",
    )
    problems += _case(
        "pending promotion of the same rc is allowed (release re-run)",
        lambda: evaluate("v0.1.8-rc2", same_rc),
        None,
    )
    problems += _case(
        "--final-only ignores a pending promotion",
        lambda: evaluate("v0.1.8-rc2", other_rc, final_only=True),
        None,
    )
    problems += _case(
        "--pending-only ignores an existing final tag",
        lambda: evaluate("v0.1.8-rc2", promoted, pending_only=True),
        None,
    )
    problems += _case(
        "a final tag is not a release candidate",
        lambda: evaluate("v0.1.8", clean, final_only=True),
        2,
        "not a release candidate",
    )
    problems += _case("malformed tag refused", lambda: evaluate("0.1.8", clean), 2, "is not vX.Y.Z-rcN")

    for problem in problems:
        print(f"self-test: {problem}", file=sys.stderr)
    if problems:
        return 1
    print(f"self-test lulus ({CASES} kasus)")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--tag", help="the rc tag being prepared or released, e.g. v0.1.8-rc2")
    parser.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY"), help="owner/name (default: GITHUB_REPOSITORY)")
    parser.add_argument("--final-only", action="store_true", help="check only that the final tag does not exist")
    parser.add_argument("--pending-only", action="store_true", help="check only that no promotion of the same version is pending")
    parser.add_argument("--self-test", action="store_true", help="run the built-in cases and exit")
    args = parser.parse_args(argv)

    if args.self_test:
        return self_test()
    if not args.tag:
        parser.error("--tag is required unless --self-test is given")
    if args.final_only and args.pending_only:
        parser.error("--final-only and --pending-only are mutually exclusive")
    if not args.repo:
        parser.error("--repo is required when GITHUB_REPOSITORY is unset")

    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    if not token:
        fail("GITHUB_TOKEN is not set: this gate reads the tag list and the promote runs")

    own_run = os.environ.get("GITHUB_RUN_ID")
    version, final = evaluate(
        args.tag,
        Api(args.repo, token),
        final_only=args.final_only,
        pending_only=args.pending_only,
        own_run=int(own_run) if own_run and own_run.isdigit() else None,
    )
    print(f"ok: {final} is still free and no promotion of {version} is pending")
    return 0


if __name__ == "__main__":
    sys.exit(main())
