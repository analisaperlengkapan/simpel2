#!/usr/bin/env python3
"""Dispatch promote.yml for an rc tag, then wait until the run is visible in the listing.

WHY THIS WAITS
--------------
`promote.yml` is dispatched by the release run after staging passes. The next release candidate's
`preflight` decides whether it may touch staging by listing the promote runs: a pending promotion of the
same version means staging must not move, because that promotion creates the final tag and a staging
deploy landing first makes its approval refuse with "staging has moved on".

GitHub accepts a dispatch before the run is listed. A candidate that takes the staging lock in that window
sees neither the pending promotion nor the final tag, passes its gate, and its deploy then kills the
approval the release run just asked for. The release run holds the staging lock until this script exits,
so the script must not exit on the dispatch's acknowledgement alone: it exits when the run is listed, or
fails loudly when it never appears.

The dispatch is matched to the run by tag and by run ID: the IDs listed before the dispatch are read
first, and only a new run for this tag counts, so a previous attempt's run is never mistaken for this one.
Clock skew between the runner and GitHub is irrelevant because no timestamp is compared.

Exit 0 with the run ID on stdout when the run is listed, 2 when it is not (the caller must treat that as
an unconfirmed promotion, not a success), 3 on a malformed invocation.

Usage:  dispatch-promotion.py --repo owner/name --tag v0.1.9-rc1 [--attempts 24] [--pause 5]
        dispatch-promotion.py --self-test
"""

from __future__ import annotations

import argparse
import json
import os
import sys
import time
import urllib.error
import urllib.request

API = "https://api.github.com"
WORKFLOW = "promote.yml"


class Api:
    def __init__(self, repo: str, token: str) -> None:
        self.repo = repo
        self.token = token

    def _request(self, method: str, path: str, body: bytes | None = None) -> tuple[int, object]:
        request = urllib.request.Request(
            f"{API}{path}",
            data=body,
            method=method,
            headers={
                "Authorization": f"Bearer {self.token}",
                "Accept": "application/vnd.github+json",
                "X-GitHub-Api-Version": "2022-11-28",
                **({"Content-Type": "application/json"} if body else {}),
            },
        )
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                return response.status, json.loads(response.read() or b"null")
        except urllib.error.HTTPError as error:
            return error.code, None

    def runs(self) -> list[dict]:
        status, body = self._request("GET", f"/repos/{self.repo}/actions/workflows/{WORKFLOW}/runs?per_page=50")
        if status != 200 or not isinstance(body, dict):
            raise RuntimeError(f"cannot list {WORKFLOW} runs (HTTP {status})")
        return body.get("workflow_runs", [])

    def dispatch(self, tag: str) -> None:
        body = json.dumps({"ref": f"refs/tags/{tag}"}).encode()
        status, _ = self._request("POST", f"/repos/{self.repo}/actions/workflows/{WORKFLOW}/dispatches", body)
        # 204 is the documented answer for API version 2022-11-28; newer versions answer 200 with the run.
        if status not in (200, 201, 204):
            raise RuntimeError(f"cannot dispatch {WORKFLOW} at refs/tags/{tag} (HTTP {status})")


def wait_for_run(api: Api, tag: str, *, attempts: int, pause: float, sleep=time.sleep, echo=print) -> int | None:
    before = {str(run["id"]) for run in api.runs()}
    api.dispatch(tag)
    for attempt in range(1, attempts + 1):
        for run in api.runs():
            if run.get("head_branch") == tag and str(run["id"]) not in before:
                echo(f"{WORKFLOW} run {run['id']} is listed for {tag}; production approval is now pending")
                return int(run["id"])
        if attempt < attempts:
            sleep(pause)
    return None


class _FakeApi:
    """Lists a fixed set of runs; `appears_after` controls when the dispatched run shows up."""

    def __init__(self, existing: list[tuple[int, str]], tag: str, appears_after: int | None) -> None:
        self.existing = existing
        self.tag = tag
        self.appears_after = appears_after
        self.calls = 0
        self.dispatched: list[str] = []
        self.pending = False

    def runs(self) -> list[dict]:
        self.calls += 1
        runs = [{"id": run, "head_branch": branch} for run, branch in self.existing]
        if self.pending and self.appears_after is not None and self.calls > self.appears_after:
            runs.insert(0, {"id": 9001, "head_branch": self.tag})
        return runs

    def dispatch(self, tag: str) -> None:
        self.dispatched.append(tag)
        self.pending = True


def _case(name: str, fn, expect) -> list[str]:
    try:
        got = fn()
    except Exception as error:  # noqa: BLE001 - a raise is a result the cases check
        got = f"raised {error}"
    return [] if got == expect else [f"{name}: got {got!r}, expected {expect!r}"]


def self_test() -> int:
    problems: list[str] = []
    quiet = lambda *_: None  # noqa: E731

    def immediate():
        api = _FakeApi([(1, "v0.1.8-rc1")], "v0.1.9-rc1", appears_after=1)
        return wait_for_run(api, "v0.1.9-rc1", attempts=3, pause=0, sleep=quiet, echo=quiet)

    def after_three():
        api = _FakeApi([], "v0.1.9-rc1", appears_after=3)
        return wait_for_run(api, "v0.1.9-rc1", attempts=6, pause=0, sleep=quiet, echo=quiet)

    def never():
        api = _FakeApi([], "v0.1.9-rc1", appears_after=None)
        return wait_for_run(api, "v0.1.9-rc1", attempts=3, pause=0, sleep=quiet, echo=quiet)

    def stale_run_not_mistaken():
        # A run for this very tag exists BEFORE the dispatch: it must not count as this dispatch's run.
        api = _FakeApi([(77, "v0.1.9-rc1")], "v0.1.9-rc1", appears_after=None)
        return wait_for_run(api, "v0.1.9-rc1", attempts=2, pause=0, sleep=quiet, echo=quiet)

    def other_tag_ignored():
        api = _FakeApi([(5, "v0.1.8-rc2")], "v0.1.9-rc1", appears_after=None)
        return wait_for_run(api, "v0.1.9-rc1", attempts=2, pause=0, sleep=quiet, echo=quiet)

    def dispatch_once():
        api = _FakeApi([], "v0.1.9-rc1", appears_after=1)
        wait_for_run(api, "v0.1.9-rc1", attempts=4, pause=0, sleep=quiet, echo=quiet)
        return api.dispatched

    problems += _case("a run that is listed at once is returned", immediate, 9001)
    problems += _case("a run that is listed later is waited for", after_three, 9001)
    problems += _case("a run that never appears is not invented", never, None)
    problems += _case("an earlier run for the same tag is not mistaken for this one", stale_run_not_mistaken, None)
    problems += _case("a run for another tag is ignored", other_tag_ignored, None)
    problems += _case("the dispatch names the tag exactly once", dispatch_once, ["v0.1.9-rc1"])

    for problem in problems:
        print(f"self-test: {problem}", file=sys.stderr)
    if problems:
        return 1
    print("self-test lulus (6 kasus)")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY"), help="owner/name (default: GITHUB_REPOSITORY)")
    parser.add_argument("--tag", help="the rc tag to promote, e.g. v0.1.9-rc1")
    parser.add_argument("--attempts", type=int, default=24, help="listing attempts before giving up (default 24)")
    parser.add_argument("--pause", type=float, default=5.0, help="seconds between attempts (default 5)")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args(argv)

    if args.self_test:
        return self_test()
    if not args.repo or not args.tag:
        parser.error("--repo and --tag are required (or set GITHUB_REPOSITORY)")

    token = os.environ.get("GITHUB_TOKEN") or os.environ.get("GH_TOKEN")
    if not token:
        print("REFUSED: GITHUB_TOKEN is not set: the dispatch needs it", file=sys.stderr)
        return 2

    try:
        run_id = wait_for_run(Api(args.repo, token), args.tag, attempts=args.attempts, pause=args.pause)
    except RuntimeError as error:
        print(f"REFUSED: {error}", file=sys.stderr)
        return 2

    if run_id is None:
        print(
            f"REFUSED: {WORKFLOW} accepted the dispatch for {args.tag} but no run appeared in the listing "
            f"after {args.attempts} attempts. Production approval is NOT visible to the next candidate, so "
            f"this release must not be treated as dispatched: check the workflow runs page and dispatch by hand.",
            file=sys.stderr,
        )
        return 2
    print(run_id)
    return 0


if __name__ == "__main__":
    sys.exit(main())
