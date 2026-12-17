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
DISPATCH_SCRIPT = "dispatch-promotion.py"
STAGING_GROUP = "deploy-staging"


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


def _strip_comment(line: str) -> str:
    """Drop a trailing `#` comment, keeping `#` inside quotes. Job IDs never contain one."""
    out: list[str] = []
    quote = ""
    for char in line:
        if quote:
            out.append(char)
            if char == quote:
                quote = ""
        elif char in "'\"":
            quote = char
            out.append(char)
        elif char == "#":
            break
        else:
            out.append(char)
    return "".join(out).rstrip()


def workflow_jobs(text: str) -> dict[str, dict[str, object]]:
    """The bits of a workflow this check reads, without a YAML parser (the runner has none).

    `needs` is parsed into job IDs from all three shapes GitHub accepts — scalar, inline list and block
    list — with comments removed, so a name that only appears in a comment never counts as a dependency.
    """
    jobs: dict[str, dict[str, object]] = {}
    current: str | None = None
    in_jobs = False
    collecting: str | None = None
    for raw in text.splitlines():
        line = _strip_comment(raw)
        if not line.strip():
            continue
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
            jobs[current] = {
                "environment": False,
                "runs_gate": False,
                "dispatches_promotion": False,
                "needs": [],
                "uses": "",
                "concurrency": "",
            }
            collecting = None
            continue
        if current is None:
            continue
        key = re.match(r"^    ([A-Za-z0-9_-]+):\s*(.*)$", line)
        if key:
            name, value = key.group(1), key.group(2).strip()
            collecting = None
            if name == "needs":
                if value.startswith("["):
                    jobs[current]["needs"] = [
                        item.strip().strip("'\"") for item in value.strip("[]").split(",") if item.strip()
                    ]
                elif value:
                    jobs[current]["needs"] = [value.strip("'\"")]
                else:
                    collecting = "needs"
            elif name == "environment":
                jobs[current]["environment"] = True
            elif name == "uses":
                jobs[current]["uses"] = value.strip("'\"")
            elif name == "concurrency":
                if value:
                    jobs[current]["concurrency"] = value
                else:
                    collecting = "concurrency"
            continue
        if collecting == "needs":
            item = re.match(r"^\s+-\s*['\"]?([A-Za-z0-9_-]+)['\"]?\s*$", line)
            if item:
                jobs[current]["needs"].append(item.group(1))
                continue
            collecting = None
        if collecting == "concurrency":
            group = re.match(r"^\s+group:\s*(.+)$", line)
            if group:
                jobs[current]["concurrency"] = group.group(1).strip()
                continue
            collecting = None
        if GATE_SCRIPT in line:
            jobs[current]["runs_gate"] = True
        if DISPATCH_SCRIPT in line:
            jobs[current]["dispatches_promotion"] = True
    return jobs


def check_workflows(workflow_dir: Path) -> list[str]:
    problems: list[str] = []
    reusable_path = workflow_dir / "staging-release.yml"
    if not reusable_path.exists():
        return [f"{reusable_path.name} is missing: the staging leg must hold one lock across the gate, the deploy and the dispatch"]
    reusable = workflow_jobs(reusable_path.read_text(encoding="utf-8"))

    gates = sorted(name for name, job in reusable.items() if job["runs_gate"])
    if len(gates) != 1:
        problems.append(f"staging-release.yml: expected exactly one job to run {GATE_SCRIPT}, found {gates or 'none'}")
    for name in gates:
        if reusable[name]["environment"]:
            problems.append(
                f"staging-release.yml: job {name!r} runs the gate inside an environment: GitHub records the "
                f"deployment when the job starts, so a refusal still moves staging and blocks the candidate "
                f"that is waiting for approval"
            )
    deploys = sorted(name for name, job in reusable.items() if job["environment"])
    if not deploys:
        problems.append("staging-release.yml: no job names the staging environment, so nothing deploys")
    for name in deploys:
        if not any(gate in reusable[name]["needs"] for gate in gates):
            problems.append(
                f"staging-release.yml: {name!r} must need the gate job, otherwise it can deploy without it"
            )
    dispatchers = sorted(name for name, job in reusable.items() if job["dispatches_promotion"])
    if not dispatchers:
        problems.append(
            f"staging-release.yml: no job runs {DISPATCH_SCRIPT}, so nothing dispatches promote.yml and waits "
            f"for the run to be listed"
        )
    for name in dispatchers:
        if not any(deploy in reusable[name]["needs"] for deploy in deploys):
            problems.append(
                f"staging-release.yml: {name!r} must need the staging deploy, so one lock covers the gate, "
                f"the deploy and the dispatch"
            )

    release = workflow_jobs((workflow_dir / "release.yml").read_text(encoding="utf-8"))
    callers = sorted(name for name, job in release.items() if str(job["uses"]).endswith("staging-release.yml"))
    if not callers:
        problems.append("release.yml: no job calls staging-release.yml")
    for name in callers:
        if STAGING_GROUP not in str(release[name]["concurrency"]):
            problems.append(
                f"release.yml: {name!r} must hold the deploy-staging concurrency group, otherwise the gate, "
                f"the deploy and the dispatch are not under one lock"
            )
    for name, job in release.items():
        if job["runs_gate"] and job["environment"]:
            problems.append(
                f"release.yml: job {name!r} runs the gate inside an environment: a refusal would still record "
                f"a staging deployment"
            )

    prepare = workflow_jobs((workflow_dir / "prepare-release.yml").read_text(encoding="utf-8"))
    if not any(job["runs_gate"] for job in prepare.values()):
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


def _workflow_case(name: str, files: dict[str, str], expect_ok: bool, needle: str = "") -> list[str]:
    with tempfile.TemporaryDirectory() as tmp:
        directory = Path(tmp)
        for filename, content in files.items():
            (directory / filename).write_text(content, encoding="utf-8")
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
  staging-release:
    needs: [validate, publish]
    uses: ./.github/workflows/staging-release.yml
    concurrency:
      group: deploy-staging
      cancel-in-progress: false
"""

GOOD_REUSABLE = """jobs:
  preflight:
    steps:
      - run: python3 -I infra/scripts/check-release-tag-window.py --tag x
  deploy:
    needs: [preflight]
    environment:
      name: staging
    steps:
      - uses: actions/checkout@v7
  request-promotion:
    needs: [deploy]
    steps:
      - run: python3 -I infra/scripts/dispatch-promotion.py --repo o/r --tag x
"""

GOOD = {"release.yml": GOOD_RELEASE, "staging-release.yml": GOOD_REUSABLE, "prepare-release.yml": GOOD_PREPARE}

# The three shapes GitHub accepts for `needs`, each of which must pass.
NEEDS_BLOCK_LIST = GOOD_REUSABLE.replace("    needs: [preflight]\n", "    needs:\n      - preflight\n")
NEEDS_SCALAR = GOOD_REUSABLE.replace("    needs: [preflight]\n", "    needs: preflight\n")
# A name that only appears in a comment is not a dependency.
NEEDS_COMMENT_ONLY = GOOD_REUSABLE.replace("    needs: [preflight]\n", "    needs: [validate]  # preflight\n")

BAD_GATE_IN_ENVIRONMENT = GOOD_REUSABLE.replace(
    """  deploy:
    needs: [preflight]
    environment:""",
    """  deploy:
    needs: [preflight]
    steps:
      - run: python3 -I infra/scripts/check-release-tag-window.py --tag x
    environment:""",
)
BAD_NO_CALLER_LOCK = GOOD_RELEASE.replace("""    concurrency:
      group: deploy-staging
      cancel-in-progress: false
""", "")
BAD_DISPATCH_UNLOCKED = GOOD_REUSABLE.replace("    needs: [deploy]\n", "    needs: [preflight]\n")
# A dispatch that stops at GitHub's acknowledgement: the run may not be listed yet, and the next
# candidate's gate would see no pending promotion.
BAD_DISPATCH_UNCONFIRMED = GOOD_REUSABLE.replace(
    "      - run: python3 -I infra/scripts/dispatch-promotion.py --repo o/r --tag x\n",
    "      - run: curl -fsS -X POST .../actions/workflows/promote.yml/dispatches\n",
)

BAD_PREPARE = """jobs:
  prepare:
    steps:
      - uses: actions/checkout@v7
"""

CASES = 17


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

    problems += _workflow_case("good workflows pass", GOOD, True)
    problems += _workflow_case(
        "needs as a block list is understood", {**GOOD, "staging-release.yml": NEEDS_BLOCK_LIST}, True
    )
    problems += _workflow_case("needs as a scalar is understood", {**GOOD, "staging-release.yml": NEEDS_SCALAR}, True)
    problems += _workflow_case(
        "a dependency named only in a comment does not count",
        {**GOOD, "staging-release.yml": NEEDS_COMMENT_ONLY},
        False,
        "must need the gate job",
    )
    problems += _workflow_case(
        "a gate inside an environment job is caught",
        {**GOOD, "staging-release.yml": BAD_GATE_IN_ENVIRONMENT},
        False,
        "inside an environment",
    )
    problems += _workflow_case(
        "a caller without the lock is caught", {**GOOD, "release.yml": BAD_NO_CALLER_LOCK}, False, "concurrency group"
    )
    problems += _workflow_case(
        "a dispatch outside the lock is caught",
        {**GOOD, "staging-release.yml": BAD_DISPATCH_UNLOCKED},
        False,
        "one lock covers",
    )
    problems += _workflow_case(
        "a dispatch that does not confirm the run is listed is caught",
        {**GOOD, "staging-release.yml": BAD_DISPATCH_UNCONFIRMED},
        False,
        "waits for the run to be listed",
    )
    problems += _workflow_case(
        "a prepare-release that never asks is caught", {**GOOD, "prepare-release.yml": BAD_PREPARE}, False, "before the bump PR"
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
