#!/usr/bin/env python3
"""Keep CI scoping honest: .github/ci-scope.json, ci.yml and the scripts must agree.

ci-scope.py decides which Rust units and e2e suites a change needs; ci.yml acts on
that decision job by job. Two ways this silently stops working, both caught here:

  * a job that was never wired to the decision runs on EVERY pull request again
    (a new `test-lib-foo` job copied from a neighbour without its `if:`), so the
    queue fills up and nobody notices which job did it;
  * the data drifts from the code it describes — a crate that belongs to no unit,
    an e2e image the table does not know, a cache name the build script spells
    differently — and the scope is computed from a picture that is no longer true.

The direction of every failure of ci-scope.py itself is "run more" (see its header).
This guard exists so that wiring mistakes cannot quietly turn that into "run
everything, always", or worse, into "skip something".

DEPENDENCIES: Python standard library only (the ARC runner image has no PyYAML);
ci.yml is scanned as text, as in check-crate-ci-coverage.py.
"""

from __future__ import annotations

import importlib.util
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORKFLOW = ROOT / ".github" / "workflows" / "ci.yml"
BUILD_SCRIPT = ROOT / "infra" / "scripts" / "ci-build-e2e-images.sh"
COMPOSE = ROOT / "docker-compose.yml"
RELEASE = ROOT / ".github" / "workflows" / "release.yml"

spec = importlib.util.spec_from_file_location("ci_scope", ROOT / "infra" / "scripts" / "ci-scope.py")
ci_scope = importlib.util.module_from_spec(spec)
spec.loader.exec_module(ci_scope)  # type: ignore[union-attr]
# The path-filter parser lives in the sibling guard (same text format, one reader).
_bs = importlib.util.spec_from_file_location(
    "check_image_build_scope", ROOT / "infra" / "scripts" / "check-image-build-scope.py"
)
check_image_build_scope = importlib.util.module_from_spec(_bs)
_bs.loader.exec_module(check_image_build_scope)  # type: ignore[union-attr]
FILTERS = ROOT / ".github" / "actions" / "detect-changes" / "action.yml"
SETUP_RUST = ROOT / ".github" / "actions" / "setup-rust" / "action.yml"

# What the guards in the `enforce-versioning` job guard. A change to any of these must
# run that job, or the guard that would have noticed the mistake never looks.
GUARDED_PATHS = (
    ".github/ci-scope.json",
    ".github/workflows/ci.yml",
    "infra/scripts/ci-scope.py",
    "infra/scripts/check-ci-scope.py",
    "infra/scripts/test_ci_scope.py",
    "infra/scripts/main-ci-base.py",
    "infra/scripts/test_main_ci_base.py",
    ".github/actions/detect-changes/action.yml",
    # The selective-release guards read the pins file, the values files, the release workflows and the
    # planner; a change to any of them has to reach the job that runs them.
    "infra/helm/simpel/values-release-pins.yaml",
    "infra/scripts/release-plan.py",
    "infra/scripts/check-release-manifest.py",
    "infra/scripts/test_release_plan.py",
    ".github/workflows/release.yml",
    ".github/workflows/promote.yml",
    # `check-ci-profiles.py` reads every application Dockerfile (each must default to the release
    # profile), so a Dockerfile-only change has to reach the job that runs it.
    "layanan/authenc/Dockerfile",
    "layanan/integrasi/Dockerfile",
    "layanan/perlengkapan/Dockerfile",
    "layanan/secreton/Dockerfile",
    "antarmuka/portal/Dockerfile",
    "antarmuka/perlengkapan/Dockerfile",
)

JOB_RE = re.compile(r"^ {2}([A-Za-z0-9_-]+):\s*$", re.M)

# Jobs that run per unit / per suite and therefore MUST be gated on the decision.
# Matched by id prefix so a new job in the family is caught the day it is added.
# `e2e-build-images` is deliberately exempt: it is gated on the union of the suites that run. There is no
# gate-only `build-*` job any more (a compile is covered by clippy, the tests and the e2e image build of the
# same Dockerfile), so every `build-*` job is expected to be per-unit and gated on the decision.
SCOPED_PREFIXES = ("test-", "build-", "clippy-", "e2e-")
SCOPED_EXEMPT = {"e2e-build-images"}

# Matrix jobs: job id -> detect output holding its matrix, and the output that says
# whether the matrix has any entry (an empty `include` is a workflow error).
MATRIX_JOBS = {
    "clippy-rust": ("clippy-matrix", "clippy-any"),
    "test-services": ("test-matrix", "test-any"),
}


def job_bodies(text: str) -> dict[str, str]:
    spans = [(m.group(1), m.start()) for m in JOB_RE.finditer(text)]
    out: dict[str, str] = {}
    for i, (job, start) in enumerate(spans):
        end = spans[i + 1][1] if i + 1 < len(spans) else len(text)
        out[job] = text[start:end]
    return out


def job_if(body: str) -> str:
    """The text of the job-level `if:` (single-line or block), comments dropped."""
    lines = body.splitlines()
    for i, line in enumerate(lines):
        if re.match(r"^ {4}if:", line):
            parts = [line]
            for follow in lines[i + 1:]:
                if follow.startswith("     ") or not follow.strip():
                    parts.append(follow)
                else:
                    break
            return "\n".join(p for p in parts if not p.lstrip().startswith("#"))
    return ""


def check(
    workflow_text: str, cfg: dict, graph: dict, build_script: str, compose: str, release_text: str = "",
    filters_text: str = "", setup_rust_text: str = ""
) -> list[str]:
    problems: list[str] = []
    err = lambda msg: problems.append(f"::error file=.github/workflows/ci.yml::{msg}")  # noqa: E731

    for problem in ci_scope.validate(cfg, graph):
        problems.append(f"::error file=.github/ci-scope.json::{problem}")

    bodies = job_bodies(workflow_text)
    units = list(cfg["units"])

    # 1. Every scoped job is wired to the decision.
    for job, body in bodies.items():
        if job in SCOPED_EXEMPT or not job.startswith(SCOPED_PREFIXES):
            continue
        cond = job_if(body)
        if job in MATRIX_JOBS:
            matrix_out, any_out = MATRIX_JOBS[job]
            if f"needs.detect.outputs.{any_out}" not in cond:
                err(f"job `{job}` must be gated on needs.detect.outputs.{any_out} (an empty matrix is a workflow error)")
            if f"fromJson(needs.detect.outputs.{matrix_out})" not in body:
                err(f"job `{job}` must take its matrix from needs.detect.outputs.{matrix_out}")
            continue
        if job.startswith("e2e-"):
            if f"contains(fromJson(needs.detect.outputs.e2e-jobs), '{job}')" not in cond:
                err(f"e2e suite `{job}` is not gated on its own id in needs.detect.outputs.e2e-jobs: it would run on every PR")
            continue
        # per-unit jobs: test-<unit> / build-<unit>
        unit = job.split("-", 1)[1] if job.startswith("test-") else job[len("build-"):]
        if unit not in units:
            err(f"job `{job}` looks per-unit but `{unit}` is not a unit in ci-scope.json — wire it or exempt it deliberately")
            continue
        if f"contains(fromJson(needs.detect.outputs.units), '{unit}')" not in cond:
            err(f"job `{job}` is not gated on unit `{unit}` (needs.detect.outputs.units): it would run on every PR")

    for job in MATRIX_JOBS:
        if job not in bodies:
            err(f"matrix job `{job}` no longer exists; update MATRIX_JOBS in check-ci-scope.py and check-crate-ci-coverage.py")

    # 2. Every e2e suite pulls images ci-scope.json knows, and at least one.
    images = {k: v for k, v in cfg["images"].items() if not k.startswith("_")}
    suites = ci_scope.e2e_images_by_job(workflow_text)
    for job, pulled in suites.items():
        if not pulled:
            err(f"e2e suite `{job}` has no readable `for img in simpel2-...; do docker pull` loop: it would always run")
        for image in pulled:
            if image not in images:
                err(f"e2e suite `{job}` pulls `{image}`, which is not in ci-scope.json images")

    # 2b. Every image is pulled by at least one e2e suite. This is what makes the e2e image build the ONLY
    # compile of a Dockerfile in CI: a change to a unit that ships an image selects the suites that pull it,
    # and those make e2e-build-images build that image. An image no suite pulls would be compiled by nothing.
    pulled_by_some_suite = {image for pulled in suites.values() for image in pulled}
    for image in sorted(set(images) - pulled_by_some_suite):
        problems.append(
            f"::error file=.github/ci-scope.json::image `{image}` is pulled by no e2e suite in ci.yml, so a change "
            "to its unit would never build its Dockerfile in CI (there is no separate Docker build job). "
            "Give a suite its `docker pull` loop, or drop the image from `images`."
        )

    # 3. The build script's cache names are the unit names of the images.
    declared = dict(re.findall(r"\[([A-Za-z0-9_-]+)\]=([A-Za-z0-9_-]+)", build_script))
    expected = {spec_["service"]: spec_["unit"] for spec_ in images.values()}
    if declared != expected:
        problems.append(
            "::error file=infra/scripts/ci-build-e2e-images.sh::CACHE_NAME "
            f"{declared} must equal the service->unit map of ci-scope.json images {expected}"
        )

    # 4. Every image compose builds for the e2e stack is known (and vice versa).
    in_compose = set(re.findall(r"image:\s*(simpel2-[A-Za-z0-9_-]+):local", compose))
    for image in sorted(in_compose - set(images)):
        problems.append(f"::error file=docker-compose.yml::`{image}` is built by compose but missing from ci-scope.json images")
    for image in sorted(set(images) - in_compose):
        problems.append(f"::error file=.github/ci-scope.json::images lists `{image}`, which docker-compose.yml does not build")

    # 5. The shared compile cache (sccache): a job that turns it on must also report
    # how it did, or a cache that silently stopped working looks like one that is;
    # and the workflow that builds what gets SHIPPED must never use it — the cache
    # is writable by anyone on the LAN, so it may influence checks, not artifacts.
    for job, body in bodies.items():
        if 'sccache: "true"' in body and "./.github/actions/sccache-stats" not in body:
            err(f"job `{job}` enables sccache but never reports its statistics (add ./.github/actions/sccache-stats with `if: always()`)")
    if "sccache" in release_text:
        problems.append("::error file=.github/workflows/release.yml::release.yml must not use sccache: its binaries are what gets shipped")
    # cargo must call the fallback wrapper, never the sccache binary itself: sccache 0.10.0
    # cannot start when its store is unreachable (measured: `cargo build` exits 101), and
    # a cache that went away after the setup step's probe would fail the job instead of
    # slowing it down.
    if setup_rust_text:
        exports = re.findall(r'echo "RUSTC_WRAPPER=([^"]*)"', setup_rust_text)
        if not exports or any(not e.endswith("/sccache-or-rustc") for e in exports):
            problems.append(
                "::error file=.github/actions/setup-rust/action.yml::the sccache step must export "
                "RUSTC_WRAPPER=<dir>/sccache-or-rustc (the fallback wrapper), not the sccache binary: "
                f"an unreachable cache would fail the job. Found: {exports or 'no RUSTC_WRAPPER export'}"
            )

    # 6. The job that runs these guards runs when what they guard changes. Found in
    # review: a PR that only edited ci-scope.json (dropping a unit from the clippy
    # matrix) matched none of enforce-versioning's path filters, so the coverage
    # check that would have rejected it never ran. The gate is read from the job.
    if filters_text:
        gate = job_if(bodies.get("enforce-versioning", ""))
        names = tuple(dict.fromkeys(re.findall(r"needs\.detect\.outputs\.([A-Za-z0-9_-]+)", gate)))
        if not names:
            err("job `enforce-versioning` has no readable `needs.detect.outputs.*` gate: this guard cannot tell when it runs")
        else:
            patterns = check_image_build_scope.filter_patterns(filters_text, names)
            compiled = [ci_scope.glob_to_regex(p) for ps in patterns.values() for p in ps]
            for path in GUARDED_PATHS:
                if not any(rx.match(path) for rx in compiled):
                    problems.append(
                        f"::error file=.github/actions/detect-changes/action.yml::a change to `{path}` matches none of "
                        f"the path filters that gate `enforce-versioning` ({', '.join(names)}): the guards that check it "
                        "would not run. Add it to the `workflows` filter."
                    )

    return problems


def self_test(
    workflow_text: str, cfg: dict, graph: dict, build_script: str, compose: str, release_text: str = "",
    filters_text: str = "", setup_rust_text: str = ""
) -> int:
    """Each mutation below is a mistake this guard exists to catch."""
    failures = 0

    def expect(description: str, mutated_text: str | None = None, mutated_cfg: dict | None = None,
               mutated_script: str | None = None, mutated_release: str | None = None,
               mutated_filters: str | None = None, mutated_setup_rust: str | None = None, needle: str = "") -> None:
        nonlocal failures
        found = check(mutated_text if mutated_text is not None else workflow_text,
                      mutated_cfg if mutated_cfg is not None else cfg, graph,
                      mutated_script if mutated_script is not None else build_script, compose,
                      mutated_release if mutated_release is not None else release_text,
                      mutated_filters if mutated_filters is not None else filters_text,
                      mutated_setup_rust if mutated_setup_rust is not None else setup_rust_text)
        if any(needle in p for p in found):
            print(f"  ok   detects: {description}")
        else:
            print(f"::error::self-test FAILED — guard did not detect: {description}")
            failures += 1

    line = "if: contains(fromJson(needs.detect.outputs.units), 'lib-core')"
    if line in workflow_text:
        expect("a per-unit test job loses its scope condition",
               mutated_text=workflow_text.replace(line, "if: true", 1), needle="test-lib-core")
    else:
        print("::error::self-test is stale: test-lib-core's scope condition is not where expected")
        failures += 1

    suite = "contains(fromJson(needs.detect.outputs.e2e-jobs), 'e2e-portal')"
    if suite in workflow_text:
        expect("an e2e suite loses its scope condition",
               mutated_text=workflow_text.replace(suite, "true", 1), needle="e2e-portal")
    else:
        print("::error::self-test is stale: e2e-portal's scope condition is not where expected")
        failures += 1

    expect("a new per-unit job is copied without the condition",
           mutated_text=workflow_text + "\n  test-lib-newcomer:\n    needs: detect\n    runs-on: x\n",
           needle="test-lib-newcomer")

    no_unit = json.loads(json.dumps(cfg))
    no_unit["units"]["lib-core"]["packages"] = []
    expect("a workspace crate belongs to no unit", mutated_cfg=no_unit, needle="lib-core")

    unknown_image = json.loads(json.dumps(cfg))
    unknown_image["images"].pop("simpel2-portal")
    expect("an e2e suite pulls an image the table does not know", mutated_cfg=unknown_image, needle="simpel2-portal")

    ghost_image = json.loads(json.dumps(cfg))
    ghost_image["images"]["simpel2-ghost"] = {"unit": "layanan-secreton", "service": "ghost"}
    expect("an image exists that no e2e suite pulls, so its Dockerfile is compiled by nothing",
           mutated_cfg=ghost_image, needle="pulled by no e2e suite")

    expect("a gate-only build job comes back without a scope condition",
           mutated_text=workflow_text + "\n  build-newcomer:\n    needs: detect\n    runs-on: x\n",
           needle="build-newcomer")

    stats = "      - uses: ./.github/actions/sccache-stats\n        if: always()\n"
    if stats in workflow_text:
        expect("a job enables sccache but stops reporting its statistics",
               mutated_text=workflow_text.replace(stats, "", 1), needle="statistics")
    else:
        print("::error::self-test is stale: no sccache-stats step in the expected form")
        failures += 1

    expect("the release workflow starts using sccache",
           mutated_release=release_text + "\n      - uses: ./.github/actions/setup-rust\n        with:\n          sccache: \"true\"\n",
           needle="release.yml")

    wrapper_export = 'echo "RUSTC_WRAPPER=$dest/sccache-or-rustc"'
    if wrapper_export in setup_rust_text:
        expect("cargo is pointed at the sccache binary instead of the fallback wrapper",
               mutated_setup_rust=setup_rust_text.replace(wrapper_export, 'echo "RUSTC_WRAPPER=$dest/sccache"', 1),
               needle="fallback wrapper")
    else:
        print("::error::self-test is stale: the RUSTC_WRAPPER export is not in the expected form")
        failures += 1

    config_line = "            - '.github/ci-scope.json'\n"
    if config_line in filters_text:
        expect("a change to ci-scope.json alone would not run the guards that check it",
               mutated_filters=filters_text.replace(config_line, "", 1), needle="ci-scope.json")
    else:
        print("::error::self-test is stale: ci-scope.json is not in the workflows filter in the expected form")
        failures += 1

    docker_gate = "needs.detect.outputs.shell == 'true' || needs.detect.outputs.docker == 'true'"
    if docker_gate in workflow_text:
        expect("a Dockerfile-only change would not run the guard that checks the release profile default",
               mutated_text=workflow_text.replace(docker_gate, "needs.detect.outputs.shell == 'true'", 1),
               needle="Dockerfile")
    else:
        print("::error::self-test is stale: enforce-versioning is not gated on the docker filter in the expected form")
        failures += 1

    expect("the build script spells a cache name differently",
           mutated_script=build_script.replace("[portal]=antarmuka-portal", "[portal]=portal", 1),
           needle="CACHE_NAME")
    return failures


def main() -> int:
    workflow_text = WORKFLOW.read_text(encoding="utf-8")
    cfg = ci_scope.load_config(ROOT)
    graph = ci_scope.load_workspace(ROOT)
    build_script = BUILD_SCRIPT.read_text(encoding="utf-8")
    compose = COMPOSE.read_text(encoding="utf-8")
    release_text = RELEASE.read_text(encoding="utf-8")

    filters_text = FILTERS.read_text(encoding="utf-8")
    setup_rust_text = SETUP_RUST.read_text(encoding="utf-8")

    if self_test(workflow_text, cfg, graph, build_script, compose, release_text, filters_text, setup_rust_text):
        return 1
    problems = check(workflow_text, cfg, graph, build_script, compose, release_text, filters_text, setup_rust_text)
    for problem in problems:
        print(problem)
    if problems:
        print(f"\n{len(problems)} CI scoping problem(s) found.", file=sys.stderr)
        return 1
    scoped = sum(
        1 for j in job_bodies(workflow_text)
        if j.startswith(SCOPED_PREFIXES) and j not in SCOPED_EXEMPT
    )
    print(f"CI scoping is consistent: {len(cfg['units'])} units, {scoped} scoped jobs, "
          f"{len(ci_scope.e2e_images_by_job(workflow_text))} e2e suites.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
