#!/usr/bin/env python3
"""Keep three promises about the image builds that nothing else enforces.

1. A CHANGE THAT CAN BREAK AN IMAGE BUILD MUST REACH AN IMAGE BUILD.
   CI compiles each of the six images exactly once, in `e2e-build-images`, on pull
   requests and on pushes to main alike: there is no separate `Build Docker` job, the
   Dockerfiles are the same and so is the profile. `e2e-build-images` builds the images
   that the e2e suites selected by `infra/scripts/ci-scope.py` pull. An image reads more
   than its own directory: the portal and perlengkapan Dockerfiles `COPY . .` and then
   run `infra/scripts/*` inside the build, and the root `.dockerignore` decides what
   every context holds. A change to one of those files breaks the image without touching
   any Rust, and if the scope decision classified it as "no effect" CI is green and main
   breaks.

   The list of such files is DERIVED here, from the Dockerfiles themselves: the
   Dockerfile, `.dockerignore` (for a root context), every `COPY` source from the build
   context, and every `/workspace/<path>` a RUN/WORKDIR line reads. Each is then run
   through the real scope decision (`ci-scope.py`, the same code the `detect` job runs)
   and must select the suite that makes `e2e-build-images` build that image. A
   hand-written list would be the same mistake again: correct on the day it was
   written, silent on the day a Dockerfile starts running one more script.

2. A RELEASE IMAGE IS BUILT FROM SOURCE AND NOTHING ELSE.
   The BuildKit cache lives in the in-cluster registry, which speaks plain HTTP and
   has no authentication. Whoever can reach it can replace a cached layer, and a
   build that imports the cache would put that layer into the image that gets
   promoted and deployed. ci.yml may use the cache (its images are never
   deployed); release.yml must not.

3. A CACHE THAT CI READS MUST HAVE ONE TRUSTED WRITER.
   CI builds every image with the cheap `e2e` Cargo profile, on every trigger. Their
   layers live in `cache/<image>-e2e:main`: read and written only by
   infra/scripts/ci-build-e2e-images.sh, and written only on a trusted push to main.
   Nothing else in ci.yml may export a cache, or a pull request could write what
   main imports.

STDLIB ONLY: the ARC runner image ships neither PyYAML nor yq, so the workflow and
the filter file are scanned as text, as in the sibling guards.
"""
from __future__ import annotations

import importlib.util
import json
import re
import sys
from pathlib import Path
from typing import Callable

ROOT = Path(__file__).resolve().parents[2]
CI = ROOT / ".github" / "workflows" / "ci.yml"
RELEASE = ROOT / ".github" / "workflows" / "release.yml"
E2E_SCRIPT = ROOT / "infra" / "scripts" / "ci-build-e2e-images.sh"

_spec = importlib.util.spec_from_file_location("ci_scope", ROOT / "infra" / "scripts" / "ci-scope.py")
ci_scope = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(ci_scope)  # type: ignore[union-attr]

# `- { name: antarmuka-portal, dockerfile: antarmuka/portal/Dockerfile, tier: "..." }`: the one list of
# images, the catalogue in release.yml's `plan` job. Its names are the unit names of ci-scope.json.
CATALOGUE_RE = re.compile(r"-\s*\{\s*name:\s*([\w-]+)\s*,\s*dockerfile:\s*([\w./-]+)\s*,")
WORKSPACE_REF_RE = re.compile(r"/workspace/([A-Za-z0-9_./-]+)")

# Anything that makes a release build read a shared, unauthenticated store.
RELEASE_FORBIDDEN = (
    (re.compile(r"type=registry"), "a registry cache (`type=registry`)"),
    (re.compile(r"buildkitd-config"), "a BuildKit config that trusts the plain-HTTP registry"),
    (re.compile(r"172\.15\.10\.252"), "the in-cluster registry's address"),
    (re.compile(r"cache-registry"), "a `cache-registry` input"),
)

# Reach: repo path -> names of the images (unit names) whose build the scope decision selects for a change to it.
Reach = Callable[[str], set[str]]


def code_lines(text: str) -> list[str]:
    """Lines with comments dropped: a comment may name what it forbids."""
    return [ln for ln in text.splitlines() if not ln.lstrip().startswith("#")]


def glob_to_regex(pattern: str) -> re.Pattern[str]:
    out, i = "", 0
    while i < len(pattern):
        if pattern.startswith("**/", i):
            out += "(?:.*/)?"
            i += 3
        elif pattern.startswith("**", i):
            out += ".*"
            i += 2
        elif pattern[i] == "*":
            out += "[^/]*"
            i += 1
        else:
            out += re.escape(pattern[i])
            i += 1
    return re.compile(f"^{out}$")


def filter_patterns(filters_text: str, names: tuple[str, ...]) -> dict[str, list[str]]:
    """`name:` followed by `- 'glob'` lines, inside the paths-filter block."""
    found: dict[str, list[str]] = {}
    current: str | None = None
    for line in filters_text.splitlines():
        m = re.match(r"^ {10}([A-Za-z0-9_-]+):\s*$", line)
        if m:
            current = m.group(1) if m.group(1) in names else None
            if current:
                found[current] = []
            continue
        m = re.match(r"^ {12}-\s*'([^']+)'\s*$", line)
        if m and current:
            found[current].append(m.group(1))
    return found


def build_inputs(dockerfile: str, text: str, context: str) -> set[str]:
    """Repo paths an image build reads, derived from its Dockerfile."""
    inputs = {dockerfile}
    if context == ".":
        inputs.add(".dockerignore")
    for line in code_lines(text):
        stripped = line.strip()
        if stripped.upper().startswith(("COPY ", "ADD ")):
            if "--from=" in stripped:
                continue  # copies a build stage's output, not a repo file
            parts = [p for p in stripped.split()[1:] if not p.startswith("--")]
            for src in parts[:-1]:  # the last word is the destination
                src = src.removeprefix("./")
                if src not in {".", ""}:
                    inputs.add(src)
            continue
        for ref in WORKSPACE_REF_RE.findall(line):
            inputs.add(ref.rstrip("/"))
    return inputs


def cache_writer_problems(ci_text: str, script_text: str) -> list[str]:
    """Promise 3: the only cache CI touches is written by a trusted main push, for one profile."""
    problems: list[str] = []
    script = "\n".join(code_lines(script_text))
    ci = "\n".join(code_lines(ci_text))
    where = "infra/scripts/ci-build-e2e-images.sh"

    # the e2e script is the one reader and writer: `-e2e` ref, main-only write gate
    ref = re.search(r'ref="[^"]*/\$\{name\}([^"]*)"', script)
    if not ref:
        problems.append(f"::error file={where}::no cache `ref=` found: this guard measures nothing")
    elif "-e2e" not in ref.group(1):
        problems.append(
            f"::error file={where}::the cache ref lost its `-e2e` suffix: the layers in it are those of the cheap "
            "`e2e` Cargo profile, and a ref without the suffix would mix them with another profile's"
        )
    if re.search(r"cache-to:|cache-to=", ci):
        problems.append(
            "::error file=.github/workflows/ci.yml::ci.yml exports a build cache itself: its only writer must be the "
            "main-gated e2e script, or a pull request could write what main imports"
        )
    if re.search(r"&&\s*''\s*\|\|", ci):
        problems.append(
            "::error file=.github/workflows/ci.yml::`cond && '' || x` never evaluates to '' (empty string "
            "is falsy); write the condition on the other side or use two steps"
        )
    gate = re.search(r"E2E_CACHE_WRITE:\s*>-?\s*\n?(.*?)\n\s{8}run:", ci_text, re.S)
    if not gate or "refs/heads/main" not in gate.group(1):
        problems.append(
            "::error file=.github/workflows/ci.yml::E2E_CACHE_WRITE is not limited to "
            "`github.ref == 'refs/heads/main'`"
        )

    return problems


def check(ci_text: str, release_text: str, dockerfiles: dict[str, str], script_text: str, reach: Reach) -> list[str]:
    problems: list[str] = []
    problems += cache_writer_problems(ci_text, script_text)
    catalogue = CATALOGUE_RE.findall(release_text)
    if not catalogue:
        return ["::error file=.github/workflows/release.yml::no image catalogue found: this guard measures nothing"]

    for image, dockerfile in catalogue:
        text = dockerfiles.get(dockerfile)
        if text is None:
            problems.append(f"::error file=.github/workflows/release.yml::`{image}` builds {dockerfile}, which does not exist")
            continue
        for path in sorted(build_inputs(dockerfile, text, ".")):
            if image not in reach(path):
                problems.append(
                    f"::error file=.github/ci-scope.json::image `{image}` reads `{path}` ({dockerfile}), but a change "
                    "to it does not select the e2e suite that makes e2e-build-images build that image: CI compiles "
                    "each Dockerfile only there, so the change reaches no image build. Classify the path in "
                    "ci-scope.json `paths` (everything or e2e_only), not in no_effect."
                )

    for rx, what in RELEASE_FORBIDDEN:
        for line in code_lines(release_text):
            if rx.search(line):
                problems.append(
                    f"::error file=.github/workflows/release.yml::release.yml uses {what}: "
                    "the cache registry is unauthenticated plain HTTP, so a release image would "
                    f"be built from layers anyone on the network could have replaced ({line.strip()[:80]})"
                )
                break
    return problems


def make_reach(ci_text: str, cfg: dict, graph: dict) -> Reach:
    """What the real scope decision selects for a change to one path."""
    images = {k: v for k, v in cfg["images"].items() if not k.startswith("_")}
    cache: dict[str, set[str]] = {}

    def reach(path: str) -> set[str]:
        if path not in cache:
            result = ci_scope.compute([path], ROOT, cfg, graph, ci_text)
            cache[path] = {images[i]["unit"] for i in result["e2e-images"] if i in images}
        return cache[path]

    return reach


def self_test(ci_text: str, release_text: str, dockerfiles: dict[str, str], script_text: str,
              cfg: dict, graph: dict) -> int:
    """Each mutation below is a mistake this guard exists to catch."""
    failures = 0
    base_reach = make_reach(ci_text, cfg, graph)

    def expect(description: str, needle: str, *, ci: str | None = None, release: str | None = None,
               docker: dict[str, str] | None = None, script: str | None = None,
               config: dict | None = None) -> None:
        nonlocal failures
        reach = make_reach(ci if ci is not None else ci_text, config, graph) if config is not None else base_reach
        found = check(ci if ci is not None else ci_text,
                      release if release is not None else release_text,
                      docker if docker is not None else dockerfiles,
                      script if script is not None else script_text, reach)
        if any(needle in p for p in found):
            print(f"  ok   detects: {description}")
        else:
            print(f"::error::self-test FAILED — guard did not detect: {description}")
            failures += 1

    # promise 1: a path an image reads is classified as having no effect
    some = next(iter(dockerfiles))
    mutated = dict(dockerfiles)
    mutated[some] = dockerfiles[some] + "\nCOPY docs/brand-new-input.txt /tmp/brand-new-input.txt\n"
    expect("a Dockerfile starts copying a file the scope decision ignores", "docs/brand-new-input.txt", docker=mutated)

    script_path = "infra/scripts/csp-script-hashes.py"
    if script_path in cfg["paths"]["e2e_only"]:
        moved = json.loads(json.dumps(cfg))
        moved["paths"]["e2e_only"].remove(script_path)
        moved["paths"]["no_effect"].append(script_path)
        expect(f"`{script_path}` is reclassified as having no effect", script_path, config=moved)
    else:
        print(f"::error::self-test is stale: `{script_path}` is not in ci-scope.json e2e_only")
        failures += 1

    expect("release.yml starts importing the registry cache", "type=registry",
           release=release_text + "\n          cache-from: type=registry,ref=host/cache/x:main\n")
    expect("release.yml trusts the plain-HTTP registry", "buildkitd-config",
           release=release_text + "\n          buildkitd-config: .github/buildkitd.toml\n")
    expect("release.yml names the cache registry", "172.15.10.252",
           release=release_text + "\n  CACHE_REGISTRY: 172.15.10.252:32000\n")

    # promise 3: the cache CI imports has one trusted writer, for one profile
    expect("the e2e cache ref loses its -e2e suffix", "lost its `-e2e` suffix",
           script=script_text.replace("-e2e:main", ":main"))
    expect("a ci.yml step starts exporting a cache", "exports a build cache",
           ci=ci_text + "\n          cache-to: type=registry,ref=x\n")
    gate = re.search(r"E2E_CACHE_WRITE:\s*>-?\s*\n?(.*?)\n\s{8}run:", ci_text, re.S)
    if gate:
        expect("E2E_CACHE_WRITE loses the main-only guard", "E2E_CACHE_WRITE is not limited",
               ci=ci_text.replace(gate.group(1), gate.group(1).replace("refs/heads/main", "refs/heads/x")))
    else:
        print("::error::self-test is stale: E2E_CACHE_WRITE not found in the expected form")
        failures += 1
    return failures


def main() -> int:
    ci_text = CI.read_text(encoding="utf-8")
    release_text = RELEASE.read_text(encoding="utf-8")
    script_text = E2E_SCRIPT.read_text(encoding="utf-8")
    cfg = ci_scope.load_config(ROOT)
    graph = ci_scope.load_workspace(ROOT)
    dockerfiles = {
        dockerfile: (ROOT / dockerfile).read_text(encoding="utf-8")
        for _, dockerfile in CATALOGUE_RE.findall(release_text)
        if (ROOT / dockerfile).is_file()
    }
    if self_test(ci_text, release_text, dockerfiles, script_text, cfg, graph):
        return 1
    problems = check(ci_text, release_text, dockerfiles, script_text, make_reach(ci_text, cfg, graph))
    for problem in problems:
        print(problem)
    if problems:
        print(f"\n{len(problems)} image-build scoping problem(s) found.", file=sys.stderr)
        return 1
    inputs = sum(len(build_inputs(d, t, ".")) for d, t in dockerfiles.items())
    print(f"Image builds are reachable: {len(dockerfiles)} Dockerfiles, {inputs} derived inputs all select an "
          f"e2e-build-images build of their image; release.yml reads no shared build cache; the CI cache has one "
          f"main-only writer.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
