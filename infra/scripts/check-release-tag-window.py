#!/usr/bin/env python3
"""Refuse a release candidate whose final tag can no longer be created.

`promote.yml` creates `vX.Y.Z` from an rc only while two things hold:

  * no promotion of the same version is pending — approving it creates `vX.Y.Z`,
    and a staging deploy that lands first makes that approval refuse with
    "staging has moved on";
  * `vX.Y.Z` does not exist yet — the guard refuses a final tag that points at
    another commit, so every rc of an already promoted version is dead on
    arrival.

Both facts are one API read each, but they are only discovered today at
promote time: after the images were built, after staging was redeployed, and
after the owner approved. This script asks the same two questions at the two
earlier points where the answer still changes what you do:

  * `prepare-release.yml`, before the bump PR exists — no rc is cut for a
    version that can no longer be promoted;
  * `release.yml` `preflight-staging`, before the staging deploy — both
    questions again, because the validate job's answer can go stale during a
    40-minute build.

The order matters. Pending promotions are read FIRST: a promotion that
completes between the two reads creates the final tag, which the second read
then sees. The other order leaves a window where both reads come back clear
although the version was just released.

The gate must run in a job that names no `environment:`. GitHub records the
deployment when the job starts, before any step can refuse, and that record is
what `promote.yml` compares against — a refusal inside `deploy-staging` would
make the earlier candidate's approval fail. `--check-workflows` keeps that
property: it fails if the gate is placed in a job with an environment, or if
the staging deploy does not depend on the gate job.

Exit 0 when the window is open, 2 with a reason on stderr when it is not.

Usage:  check-release-tag-window.py --tag v0.1.8-rc2
        check-release-tag-window.py --tag v0.1.8-rc2 --final-only
        check-release-tag-window.py --check-workflows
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
import tempfile
import urllib.error
import urllib.request
from pathlib import Path

TAG_RE = re.compile(r"^v(\d+)\.(\d+)\.(\d+)(?:-rc(\d+))?$")
RC_BRANCH_RE = re.compile(r"^v(\d+\.\d+\.\d+)-rc\d+$")
PENDING_STATUSES = {"queued", "in_progress", "waiting", "requested", "pending"}
API = "https://api.github.com"
GATE_SCRIPT = "check-release-tag-window.py"
GATE_JOB = "preflight-staging"
STAGING_JOB = "deploy-staging"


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
    own_run: int | None = None,
) -> tuple[str, str]:
    match = TAG_RE.fullmatch(tag)
    if match is None:
        fail(f"{tag!r} is not vX.Y.Z-rcN")
    if match.group(4) is None:
        fail(f"{tag} is not a release candidate (expected vX.Y.Z-rcN)")
    version = ".".join(match.group(i) for i in (1, 2, 3))
    final = f"v{version}"

    # Pending first: a promotion that finishes between the two reads creates the final tag, which the
    # next read catches. Reading the tag first would leave a window where both reads look clear.
    if not final_only:
        pending = [
            (run, branch)
            for run, branch in api.pending_promotions(version)
            if branch != tag and run != own_run
        ]
        if pending:
            run, branch = pending[0]
            fail(
                f"the promotion of {branch} is waiting for approval (run {run}). Approving it creates "
                f"{final}, and deploying {tag} to staging first makes that approval refuse with "
                f"'staging has moved on'. Cancel run {run} or approve it, then release {tag}."
            )

    if api.tag_exists(final):
        fail(
            f"{final} already exists: promote created it, so a later rc of {version} can never pass "
            f"its guard. Release the next patch version instead (prepare-release.yml --bump patch)."
        )

    return version, final


def workflow_jobs(text: str) -> dict[str, dict[str, object]]:
    """The bits of a workflow this check reads, without a YAML parser (the runner has none)."""
    jobs: dict[str, dict[str, object]] = {}
    current: str | None = None
    in_jobs = False
    for line in text.splitlines():
        if re.match(r"^jobs:\s*$", line):
            in_jobs = True
            continue
        if not in_jobs:
            continue
        if re.match(r"^\S", line):
            break
        header = re.match(r"^  ([A-Za-z0-9_-]+):\s*$", line)
        if header:
            current = header.group(1)
            jobs[current] = {"environment": False, "runs_gate": False, "needs": ""}
            continue
        if current is None:
            continue
        if re.match(r"^    environment:", line):
            jobs[current]["environment"] = True
        needs = re.match(r"^    needs:\s*(.*)$", line)
        if needs:
            jobs[current]["needs"] = needs.group(1)
        if GATE_SCRIPT in line:
            jobs[current]["runs_gate"] = True
    return jobs


def check_workflows(workflow_dir: Path) -> list[str]:
    problems: list[str] = []
    jobs = workflow_jobs((workflow_dir / "release.yml").read_text(encoding="utf-8"))

    gates = sorted(name for name, job in jobs.items() if job["runs_gate"])
    if not gates:
        problems.append(f"release.yml: no job runs {GATE_SCRIPT}")
    for name in gates:
        if jobs[name]["environment"]:
            problems.append(
                f"release.yml: job {name!r} runs the gate inside an environment: GitHub records the "
                f"deployment when the job starts, so a refusal still moves staging and blocks the "
                f"candidate that is waiting for approval"
            )
    if GATE_JOB not in gates:
        problems.append(f"release.yml: {GATE_JOB!r} is expected to be the job that runs the gate")
    if STAGING_JOB in jobs and GATE_JOB not in str(jobs[STAGING_JOB]["needs"]):
        problems.append(
            f"release.yml: {STAGING_JOB!r} must need {GATE_JOB!r}, otherwise the deploy can run "
            f"without the gate that authorises it"
        )

    prepare_jobs = workflow_jobs((workflow_dir / "prepare-release.yml").read_text(encoding="utf-8"))
    if not any(job["runs_gate"] for job in prepare_jobs.values()):
        problems.append(f"prepare-release.yml: no job runs {GATE_SCRIPT} before the bump PR is opened")
    return problems


class _FakeApi:
    """Answers the two reads; `order` records which question was asked first."""

    def __init__(self, tags: set[str], pending: list[tuple[int, str]]) -> None:
        self.tags = tags
        self.pending = pending
        self.order: list[str] = []

    def tag_exists(self, tag: str) -> bool:
        self.order.append("tag")
        return tag in self.tags

    def pending_promotions(self, version: str) -> list[tuple[int, str]]:
        self.order.append("pending")
        matches = (RC_BRANCH_RE.fullmatch(branch) for _, branch in self.pending)
        return [
            (run, branch)
            for (run, branch), match in zip(self.pending, matches)
            if match and match.group(1) == version
        ]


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


def _workflow_case(name: str, release: str, prepare: str, expect_ok: bool, needle: str = "") -> list[str]:
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        (directory / "release.yml").write_text(release, encoding="utf-8")
        (directory / "prepare-release.yml").write_text(prepare, encoding="utf-8")
        problems = check_workflows(directory)
    if expect_ok:
        return [f"{name}: unexpected problems {problems}"] if problems else []
    if not problems:
        return [f"{name}: expected a problem, got none"]
    if needle and not any(needle in problem for problem in problems):
        return [f"{name}: problem lacks {needle!r} ({problems})"]
    return []


GOOD_PREPARE = """jobs:
  prepare:
    steps:
      - run: python3 -I infra/scripts/check-release-tag-window.py --tag x
"""

GOOD_RELEASE = """jobs:
  preflight-staging:
    needs: [validate, publish]
    steps:
      - run: python3 -I infra/scripts/check-release-tag-window.py --tag x
  deploy-staging:
    needs: [validate, publish, preflight-staging]
    environment:
      name: staging
    steps:
      - uses: actions/checkout@v7
"""

BAD_RELEASE_GATE_IN_ENVIRONMENT = """jobs:
  preflight-staging:
    steps:
      - run: python3 -I infra/scripts/check-release-tag-window.py --tag x
  deploy-staging:
    needs: [preflight-staging]
    environment:
      name: staging
    steps:
      - run: python3 -I infra/scripts/check-release-tag-window.py --tag x
"""

BAD_RELEASE_NO_NEEDS = """jobs:
  preflight-staging:
    steps:
      - run: python3 -I infra/scripts/check-release-tag-window.py --tag x
  deploy-staging:
    environment:
      name: staging
    steps:
      - uses: actions/checkout@v7
"""

BAD_PREPARE = """jobs:
  prepare:
    steps:
      - uses: actions/checkout@v7
"""

CASES = 12


def self_test() -> int:
    clean = _FakeApi(set(), [])
    promoted = _FakeApi({"v0.1.8"}, [])
    other_rc = _FakeApi(set(), [(11, "v0.1.8-rc1")])
    same_rc = _FakeApi(set(), [(12, "v0.1.8-rc2")])
    just_finished = _FakeApi({"v0.1.8"}, [])

    problems: list[str] = []
    problems += _case("clean window passes", lambda: evaluate("v0.1.8-rc2", clean), None)
    problems += _case(
        "promoted version refused", lambda: evaluate("v0.1.8-rc2", promoted), 2, "already exists"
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
        "a final tag is not a release candidate",
        lambda: evaluate("v0.1.8", clean, final_only=True),
        2,
        "not a release candidate",
    )
    problems += _case("malformed tag refused", lambda: evaluate("0.1.8", clean), 2, "is not vX.Y.Z-rcN")
    problems += _case(
        "a promotion that finished between the reads is caught by the tag read",
        lambda: evaluate("v0.1.8-rc2", just_finished),
        2,
        "already exists",
    )
    order_probe = _FakeApi(set(), [])
    evaluate("v0.1.8-rc2", order_probe)
    if order_probe.order != ["pending", "tag"]:
        problems.append(f"reads happen in the wrong order: {order_probe.order}, expected ['pending', 'tag']")

    problems += _workflow_case("good workflows pass", GOOD_RELEASE, GOOD_PREPARE, True)
    problems += _workflow_case(
        "a gate inside an environment job is caught",
        BAD_RELEASE_GATE_IN_ENVIRONMENT,
        GOOD_PREPARE,
        False,
        "inside an environment",
    )
    problems += _workflow_case(
        "a staging deploy that does not need the gate is caught",
        BAD_RELEASE_NO_NEEDS,
        GOOD_PREPARE,
        False,
        "must need",
    )
    problems += _workflow_case(
        "a prepare-release that never asks is caught",
        GOOD_RELEASE,
        BAD_PREPARE,
        False,
        "before the bump PR",
    )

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
    parser.add_argument("--check-workflows", action="store_true", help="check where the gate is placed in the workflows")
    parser.add_argument("--workflow-dir", default=".github/workflows", help="where release.yml and prepare-release.yml live")
    parser.add_argument("--self-test", action="store_true", help="run the built-in cases and exit")
    args = parser.parse_args(argv)

    if args.self_test:
        return self_test()

    if args.check_workflows:
        problems = check_workflows(Path(args.workflow_dir))
        for problem in problems:
            print(f"FAIL: {problem}", file=sys.stderr)
        if problems:
            return 1
        print("ok: the gate runs where a refusal cannot move staging, and the deploy depends on it")
        return 0

    if not args.tag:
        parser.error("--tag is required unless --check-workflows or --self-test is given")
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
        own_run=int(own_run) if own_run and own_run.isdigit() else None,
    )
    print(f"ok: {final} is still free and no promotion of {version} is pending")
    return 0


if __name__ == "__main__":
    sys.exit(main())
