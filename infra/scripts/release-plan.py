#!/usr/bin/env python3
"""Decide which release images must be BUILT for a release, and pin the rest to what already runs.

WHY THIS EXISTS
---------------
A release used to build and deploy every image whatever changed: a one-line portal fix cost six image
builds (about fifty minutes on the shared runners), a full staging suite and a restart of every pod.
Nothing about the other five images changed, so the rebuild told nobody anything.

The rule now: an image is built only when something that can change its content changed since the
release it currently runs from. The other images keep their tag, byte for byte (same digest), and Helm
renders them from the pins file, so their pods do not restart either.

HOW "CAN CHANGE ITS CONTENT" IS DECIDED
---------------------------------------
Nothing here is a hand-written dependency list (those rot, see check-crate-ci-coverage.py). Sources:

  1. The crate graph and the unit table of `.github/ci-scope.json`, through `ci-scope.py` (the same
     derivation the pull-request CI uses): a change to a crate affects its unit and every unit that
     depends on it. Change `lib-core` and every service rebuilds; change the portal and only it does.
  2. The Dockerfiles themselves: a repository path a Dockerfile names (`infra/scripts/...`) is an input of
     THAT image, even though ci-scope calls it "e2e only".
  3. `RELEASE_WIDE` below: the few files that can change any image (root manifests and lockfile,
     toolchain, `.dockerignore`, this workflow's own build logic).

THE DIRECTION OF EVERY DOUBT IS "BUILD IT"
------------------------------------------
No baseline, an unreadable baseline, a baseline tag that is not a git tag, an unclassified path: the image
is built. Only paths that provably never reach an image (docs, tests, Helm, the other workflows) skip
work, and they are matched before ownership, so list them deliberately.

THE BASELINE IS PART OF THE DECISION
------------------------------------
Prepare Release records the verified baseline in the pins file (`# baseline: vX.Y.Z`). `check`, `plan`, and
`pins --keep-baseline` read it back, so a production release published while the bump PR is open cannot move
the plan under an already-green check. A recorded baseline is validated (final, reachable, successfully
promoted) and never silently replaced by a newer release.

COMMANDS
--------
  plan      who is built and who is reused      (--github writes $GITHUB_OUTPUT lines)
  pins      the pins file for that plan         (--write updates it in place)
  check     the committed pins file equals the plan (fails closed; the release workflow runs it)
  promoted  the images promote.yml must re-tag for a final tag (everything not pinned)
  list      the image catalogue read from release.yml

STDLIB ONLY: the ARC runner image ships neither PyYAML nor yq.
"""
from __future__ import annotations

import argparse
import importlib.util
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
RELEASE_REL = ".github/workflows/release.yml"
VALUES_REL = "infra/helm/simpel/values.yaml"
PRODUCTION_REL = "infra/helm/simpel/values-production.yaml"
PINS_REL = "infra/helm/simpel/values-release-pins.yaml"

# Files that can change ANY image. Everything else is decided by ownership.
RELEASE_WIDE = [
    "Cargo.toml",
    "Cargo.lock",
    ".cargo/**",
    "rust-toolchain",
    "rust-toolchain.toml",
    ".dockerignore",
    ".github/workflows/release.yml",
]
# NOT in the list on purpose: `infra/scripts/release-plan.py` (the planner decides who is built from the diff of
# each release; a change to the planner is not a change to any image), and `.github/actions/setup-rust/**`. It installs the toolchain for CI jobs; the images are
# compiled inside their Dockerfiles, which pin their own toolchain (check-rust-toolchain-pin.py keeps the two pins
# in step), and release.yml uses no local action that touches a build. It falls under NO_IMAGE_EFFECT below.

# Two of the files above are only "wide" when their RELEASE-RELEVANT content changed. A path is dropped from the
# change list (see `release_relevant`) only when both versions were read and are equal on that content; a
# version that cannot be read, or cannot be parsed, keeps the path wide.
#   * Cargo.toml: the `[profile.ci]` and `[profile.e2e]` tables are for CI builds and are never used by a release
#     (`--release`, profile `release`), so a change confined to them cannot change an image.
#   * release.yml: only the top-level `env:` and the `build-docker` job decide what goes into an image (context,
#     Dockerfile, build arguments, platforms). The plan, publish and deploy jobs, comments and blank lines do not.
CI_ONLY_PROFILES = ("ci", "e2e")
BUILD_JOB = "build-docker"

# Paths that never reach an image on their own: CI definitions, deploy scripts, the chart, tests, docs.
# Checked AFTER `RELEASE_WIDE` and after the Dockerfiles' own inputs, so an `infra/` script a Dockerfile
# runs (the trunk preseed, the CSP hash script) still rebuilds exactly the images that run it.
NO_IMAGE_EFFECT = [
    "infra/**",
    "tests/**",
    "docs/**",
    ".github/**",
]

# `- { name: layanan-authenc, dockerfile: layanan/authenc/Dockerfile, tier: "Backend (Rust/Axum)" }`
CATALOG_RE = re.compile(
    r"^\s*-\s*\{\s*name:\s*([A-Za-z0-9._-]+)\s*,\s*dockerfile:\s*([A-Za-z0-9._/-]+)\s*,\s*tier:\s*\"([^\"]*)\"\s*\}",
    re.M,
)
# A repository path a Dockerfile reads outside its own crates.
DOCKERFILE_PATH_RE = re.compile(r"(?<![A-Za-z0-9_.-])(infra|tests|tools|scripts)/[A-Za-z0-9_./*-]+")
FINAL_TAG_RE = re.compile(r"^v\d+\.\d+\.\d+$")
RC_TAG_RE = re.compile(r"^v\d+\.\d+\.\d+-rc\d+$")
BASELINE_RE = re.compile(r"^#\s*baseline:\s*(\S+)\s*$")


class PlanError(Exception):
    pass


class Unverifiable(PlanError):
    """The baseline CANNOT be verified (no repository, no token, the API failed). That is an error, never
    "no baseline": building everything is only the right answer when the deployment record was read and
    really holds no successful production deployment."""


def _load(name: str, filename: str):
    spec = importlib.util.spec_from_file_location(name, ROOT / "infra" / "scripts" / filename)
    mod = importlib.util.module_from_spec(spec)
    sys.modules[name] = mod
    spec.loader.exec_module(mod)  # type: ignore[union-attr]
    return mod


ci_scope = _load("ci_scope_for_release", "ci-scope.py")


# ── git ──────────────────────────────────────────────────────────────────────
def git(*args: str, root: Path = ROOT, check: bool = True) -> str:
    done = subprocess.run(["git", *args], cwd=root, capture_output=True, text=True)
    if check and done.returncode != 0:
        raise PlanError(f"git {' '.join(args)}: {done.stderr.strip() or done.stdout.strip()}")
    return done.stdout


def git_show(ref: str, rel: str, root: Path = ROOT) -> str | None:
    done = subprocess.run(["git", "show", f"{ref}:{rel}"], cwd=root, capture_output=True, text=True)
    return done.stdout if done.returncode == 0 else None


def tag_sha(tag: str, root: Path = ROOT) -> str | None:
    done = subprocess.run(
        ["git", "rev-parse", "--verify", "--quiet", f"refs/tags/{tag}^{{commit}}"],
        cwd=root, capture_output=True, text=True,
    )
    return done.stdout.strip() or None if done.returncode == 0 else None


def is_ancestor(tag: str, target: str, root: Path = ROOT) -> bool:
    """True when `tag` is a commit reachable from `target` (a branch or tag)."""
    done = subprocess.run(
        ["git", "merge-base", "--is-ancestor", f"refs/tags/{tag}^{{commit}}", target],
        cwd=root, capture_output=True, text=True,
    )
    return done.returncode == 0


def final_tags_at(sha: str, root: Path = ROOT) -> set[str]:
    """Final tags whose commit is `sha`, peeling annotated tags (promote.yml creates annotated tags)."""
    out = git(
        "for-each-ref",
        "--format=%(refname:short)%09%(objectname)%09%(*objectname)",
        "refs/tags",
        root=root,
        check=False,
    )
    tags: set[str] = set()
    for line in out.splitlines():
        parts = line.split("\t")
        if len(parts) != 3:
            continue
        name, obj, peeled = parts
        if FINAL_TAG_RE.match(name) and (peeled or obj) == sha:
            tags.add(name)
    return tags


def diff_names(base_sha: str, target: str, root: Path = ROOT) -> list[str]:
    out = git("diff", "--name-only", "--no-renames", base_sha, target, root=root)
    return [line for line in out.splitlines() if line]


# ── catalogue, chart keys, pins ──────────────────────────────────────────────
def catalogue(root: Path = ROOT) -> list[dict]:
    text = (root / RELEASE_REL).read_text(encoding="utf-8")
    found = [{"name": n, "dockerfile": d, "tier": t} for n, d, t in CATALOG_RE.findall(text)]
    if not found:
        raise PlanError(f"no image catalogue in {RELEASE_REL}: the catalogue changed shape")
    return found


def chart_keys(root: Path = ROOT) -> dict[str, str]:
    """image name -> top-level values key (`layanan-integrasi` -> `layananIntegrasi`)."""
    keys: dict[str, str] = {}
    top = None
    in_image = False
    for line in (root / VALUES_REL).read_text(encoding="utf-8").splitlines():
        m = re.match(r"^([A-Za-z0-9_-]+):", line)
        if m:
            top, in_image = m.group(1), False
        if re.match(r"^\s+image:\s*$", line):
            in_image = True
            continue
        if in_image:
            n = re.match(r"^\s+name:\s*([A-Za-z0-9._-]+)", line)
            if n and top:
                keys[n.group(1)] = top
                in_image = False
    return keys


def parse_pins(text: str | None, keys: dict[str, str]) -> dict[str, str]:
    """image name -> tag, from a pins file written by `render_pins` (strict: anything else is an error)."""
    if not text:
        return {}
    by_key = {v: k for k, v in keys.items()}
    pins: dict[str, str] = {}
    current = None
    for raw in text.splitlines():
        line = raw.rstrip()
        if not line or line.lstrip().startswith("#") or line == "{}":
            continue
        m = re.match(r"^([A-Za-z0-9_-]+):$", line)
        if m:
            current = m.group(1)
            if current not in by_key:
                raise PlanError(f"{PINS_REL}: `{current}` is not a chart image key")
            continue
        if line == "  image:":
            continue
        t = re.match(r"^    tag:\s*(\S+)$", line)
        if t and current:
            pins[by_key[current]] = t.group(1).strip("'\"")
            continue
        raise PlanError(f"{PINS_REL}: unexpected line {raw!r}")
    return pins


def parse_baseline(text: str | None) -> str | None:
    """The final tag recorded by `render_pins` as the plan's baseline, if any."""
    for raw in (text or "").splitlines():
        m = BASELINE_RE.match(raw.rstrip())
        if m:
            return m.group(1).strip("'\"")
    return None


def render_pins(reuse: dict[str, str], keys: dict[str, str], baseline: str | None = None) -> str:
    head = "# Generated by infra/scripts/release-plan.py. Do not edit by hand.\n"
    if baseline:
        # Pins and their baseline are one decision. A later production release must not silently change the
        # plan this PR was reviewed against; the tagged build reads this comment back.
        head += f"# baseline: {baseline}\n"
    head += (
        "#\n"
        "# Images this release did not rebuild keep the tag they already run (same digest). Helm renders them\n"
        "# from here and every other image from global.imageTag, so only the rebuilt services restart. The\n"
        "# file is shared by staging and production, so both compose the same images; the rc is promoted by\n"
        "# re-tagging only the images that are NOT listed.\n"
    )
    if not reuse:
        return head + "{}\n"
    body = ""
    for name in sorted(reuse, key=lambda n: keys[n]):
        body += f"{keys[name]}:\n  image:\n    tag: {reuse[name]}\n"
    return head + body


def global_image_tag(text: str | None) -> str | None:
    if not text:
        return None
    in_global = False
    for line in text.splitlines():
        if re.match(r"^global:\s*(#.*)?$", line):
            in_global = True
            continue
        if in_global and re.match(r"^\S", line) and not line.startswith("#"):
            return None
        if in_global:
            m = re.match(r"^\s+imageTag:\s*([^\s#]+)", line)
            if m:
                return m.group(1).strip("'\"")
    return None


# ── what each image reads ────────────────────────────────────────────────────
def dockerfile_inputs(root: Path, cat: list[dict]) -> dict[str, list[str]]:
    """Repository paths each Dockerfile names outside its own crates (derived, never listed here)."""
    out: dict[str, list[str]] = {}
    for item in cat:
        p = root / item["dockerfile"]
        text = p.read_text(encoding="utf-8") if p.exists() else ""
        out[item["name"]] = sorted({m.group(0).rstrip(".;:`'\"") for m in DOCKERFILE_PATH_RE.finditer(text)})
    return out


def _owns(path: str, pattern: str) -> bool:
    if any(ch in pattern for ch in "*?"):
        return ci_scope.glob_to_regex(pattern).match(path) is not None
    return path == pattern or path.startswith(pattern.rstrip("/") + "/")


def images_for_paths(
    changed: list[str],
    root: Path,
    cat: list[dict],
    *,
    cfg: dict | None = None,
    graph: dict | None = None,
    inputs: dict[str, list[str]] | None = None,
) -> dict[str, str]:
    """image name -> reason, for the images `changed` can alter. Empty dict = nothing to build."""
    cfg = cfg or ci_scope.load_config(root)
    graph = graph or ci_scope.load_workspace(root)
    inputs = inputs if inputs is not None else dockerfile_inputs(root, cat)
    names = [c["name"] for c in cat]
    unknown = [n for n in names if n not in cfg["units"]]
    if unknown:
        raise PlanError(f"image(s) {unknown} are not units of ci-scope.json: the table and the catalogue disagree")

    why: dict[str, str] = {}
    remaining: list[str] = []
    for path in changed:
        if ci_scope.matches_any(path, RELEASE_WIDE):
            return {n: f"{path} can change every image" for n in names}
        for name, paths in inputs.items():
            if any(_owns(path, p) for p in paths):
                why.setdefault(name, f"{path} (read by its Dockerfile)")
        if ci_scope.matches_any(path, NO_IMAGE_EFFECT):
            continue
        remaining.append(path)

    if remaining:
        result = ci_scope.compute(remaining, root, cfg=cfg, graph=graph, workflow_text="")
        if result["scope"] == "full":
            reason = result["why"].get("*", "a path nobody classified")
            return {n: f"everything: {reason}" for n in names}
        for unit in result["units"]:
            if unit in names:
                why.setdefault(unit, result["why"].get(unit, f"unit {unit} changed"))
    return why


# ── which changes of the two conditionally-wide files can reach an image ─────
def release_relevant_cargo(text: str) -> dict | None:
    """Root Cargo.toml as a release sees it: parsed, without the CI-only profile tables. None if unparseable."""
    try:
        import tomllib
    except ModuleNotFoundError:  # Python < 3.11
        import tomli as tomllib  # type: ignore
    try:
        data = tomllib.loads(text)
    except Exception:  # noqa: BLE001 - any parse failure means "cannot tell"
        return None
    profiles = data.get("profile")
    if isinstance(profiles, dict):
        for name in CI_ONLY_PROFILES:
            profiles.pop(name, None)
        if not profiles:
            data.pop("profile", None)
    return data


BLOCK_SCALAR_RE = re.compile(r"(?:^|[\s:-])[|>][+-]?\d?[+-]?\s*$")


EXPLICIT_INDENT_RE = re.compile(r"[|>][+-]?(\d)[+-]?\s*$")
KEY_HEADER_RE = re.compile(r"[^\s#][^#]*?:\s+(?:[!&]\S*\s+)*[|>][+-]?\d[+-]?$")
BARE_HEADER_RE = re.compile(r"(?:[!&]\S*\s+)*[|>][+-]?\d[+-]?$")


def _explicit_content_col(line: str, indent: int) -> int | None:
    """The column a block scalar's content starts at, when its header declares it (`run: |2`): the column of the
    parent node plus the digit. The parent node of `key: |2` is the mapping, at the key's column (after any
    `- ` of a compact sequence entry); of `- |2` it is the sequence entry, at the dash. None when the header has
    a form this does not recognize, and the caller then gives up on the whole workflow."""
    m = EXPLICIT_INDENT_RE.search(line)
    if not m:
        return None
    digit = int(m.group(1))
    col, body, dash_col = indent, line[indent:], None
    while body == "-" or body.startswith("- "):
        dash_col = col
        k = 1
        while k < len(body) and body[k] == " ":
            k += 1
        col, body = col + k, body[k:]
    if BARE_HEADER_RE.fullmatch(body.strip()):
        return None if dash_col is None else dash_col + digit
    if KEY_HEADER_RE.fullmatch(body.strip()):
        return col + digit
    return None


def _scan_line(line: str, quote: str) -> tuple[str, str]:
    """Scan one line, starting inside the quoted scalar `quote` ("" = outside any). Returns the line without a
    trailing YAML comment and the quote still open at its end.

    A `#` starts a comment only at the start of the line or after whitespace, and never inside a quoted scalar
    (`"a # b"`, `'a # b'`); `foo#bar` and `${{ '#' }}` are code. In a double-quoted scalar a backslash escapes the
    next character, so `\\"` does not close it; in a single-quoted one `''` is an escaped quote (it closes and
    reopens, which this loop does without a special case). A quote opens a scalar only where a value can start,
    that is not right after a letter or digit (`don't`). Where YAML sees a plain scalar this may open a quote
    YAML would not: the cost is a comment kept, never one cut."""
    i, n = 0, len(line)
    while i < n:
        ch = line[i]
        if quote:
            if quote == '"' and ch == "\\":
                i += 2
                continue
            if ch == quote:
                quote = ""
        elif ch in "\"'" and (i == 0 or not line[i - 1].isalnum()):
            quote = ch
        elif ch == "#" and (i == 0 or line[i - 1] in " \t"):
            return line[:i].rstrip(), ""
        i += 1
    return (line if quote else line.rstrip()), quote


def _structural(text: str) -> list[tuple[str, bool, int | None]] | None:
    """(line, verbatim, content column) triples: the workflow without comments or blank lines, except where a line is data.
    `verbatim` marks the lines of a block scalar (`run: |`, `script: >`) and the continuation lines of a quoted
    scalar that spans lines: there every character, `#`, trailing whitespace and blank lines included, is the value
    and stays as it was. A block scalar ends at the first non-blank line that is not indented deeper than the line
    that opened it.

    Without PyYAML (the runner image has none) this is a line scanner, not a parser, so it must be wrong only one
    way: it may keep a comment (two equal workflows then differ and everything is built), and must never cut data.
    Where it cannot tell, it says so: a quote still open at the end of the file returns None, and the caller
    treats the workflow as changed. (infra/scripts/release_plan_pyyaml_probe.py holds it to PyYAML's answer on every workflow and a seeded
    sample of hostile quoting; it is a developer tool, because a CI script may not import PyYAML. Run it after
    touching this scanner.)
    """
    out: list[tuple[str, bool, int | None]] = []
    block_indent: int | None = None
    block_col: int | None = None
    keep_trailing = False
    quote = ""
    for raw in text.splitlines():
        indent = len(raw) - len(raw.lstrip(" "))
        if block_indent is not None:
            if not raw.strip() or indent > block_indent:
                out.append((raw, True, block_col))
                continue
            block_indent = None
            # blank lines after the last line of a clipped or stripped scalar are not part of its value
            while out and out[-1][1] and not out[-1][0].strip() and not keep_trailing:
                out.pop()
        if quote:
            # a line of a quoted scalar that began on an earlier line: its blank lines are newlines of the value
            line, quote = _scan_line(raw, quote)
            out.append((line, True, None))
            continue
        line, quote = _scan_line(raw, "")
        if not line.strip():
            continue
        out.append((line, False, None))
        if not quote and BLOCK_SCALAR_RE.search(line):
            keep_trailing = "+" in line.rsplit(" ", 1)[-1]
            block_col = None
            if EXPLICIT_INDENT_RE.search(line):
                block_col = _explicit_content_col(line, indent)
                if block_col is None:
                    return None  # an indentation indicator this cannot place: cannot tell
            # the key sits after a list dash: `      - run: |` opens a scalar whose lines are indented past `run`
            block_indent = indent + (2 if line.lstrip().startswith("- ") else 0)
    if quote:
        return None
    while out and out[-1][1] and not out[-1][0].strip() and not keep_trailing:
        out.pop()
    return out


def structural_lines(text: str) -> list[str] | None:
    """`_structural` without the flags, with the original indentation."""
    pairs = _structural(text)
    return None if pairs is None else [line for line, _, _ in pairs]


def canonical_lines(text: str) -> list[str] | None:
    """The structural lines re-indented to two spaces per nesting depth, so the comparison does not depend on how
    the file happens to be indented: shifted as a whole, or written with another indent width. A line's depth is
    its place in the stack of indents seen so far. The lines of a block scalar keep their indentation relative
    to its first line (that is part of the value), and a quoted continuation keeps its own for the same reason:
    both can only make two equal workflows differ, never hide a difference."""
    pairs = _structural(text)
    if pairs is None:
        return None
    out: list[str] = []
    stack: list[int] = []
    last_depth = 0
    base: int | None = None
    for line, verbatim, content_col in pairs:
        if not verbatim:
            n = len(line) - len(line.lstrip(" "))
            while stack and n < stack[-1]:
                stack.pop()
            if not stack or n > stack[-1]:
                stack.append(n)
            last_depth = len(stack) - 1
            base = None
            # only the leading indentation goes: a trailing space can be data (`"a\\ `), and the scanner has
            # already cut everything outside a quote
            out.append("  " * last_depth + line.lstrip(" "))
        elif not line.strip():
            out.append(line)
        else:
            n = len(line) - len(line.lstrip(" "))
            if content_col is not None:
                # `|2`: the header says where the content starts, and every space past it is the script's own,
                # so a shift of the lines alone changes the value while a shift of the whole file does not
                if n < content_col:
                    return None
                base = content_col
            elif base is None:
                base = n
            out.append("  " * (last_depth + 1) + " " * max(n - base, 0) + line.lstrip(" "))
    return out


def _indent(line: str) -> int:
    return len(line) - len(line.lstrip(" "))


def _children(lines: list[str], at: int, parent_indent: int) -> list[str]:
    """The lines nested under `lines[at]`: those deeper than it (or blank, which only occur inside a scalar), and
    a sequence written at the key's own indent (`needs:` then `- a`)."""
    out: list[str] = []
    for ln in lines[at + 1:]:
        if ln.strip() and _indent(ln) <= parent_indent and not (_indent(ln) == parent_indent and ln.lstrip().startswith("- ")):
            break
        out.append(ln)
    return out


def drop_image_selection(job: list[str]) -> list[str]:
    """The build job minus the lines that only choose WHICH images it builds: its own `needs:` and `if:` and the
    `strategy.matrix` block, each with everything nested under it. Positions are relative to the job: its keys sit
    at the indentation of its first line, whatever that is. A step's `if:` is deeper than that and stays."""
    if not job:
        return job
    child = _indent(job[0])
    out: list[str] = []
    i = 0
    while i < len(job):
        ln, ind = job[i], _indent(job[i])
        key = ln.strip()
        if ind == child and re.match(r"(?:needs|if):", key):
            i += 1 + len(_children(job, i, ind))
            continue
        if ind == child and key == "strategy:":
            out.append(ln)
            nested = _children(job, i, ind)
            k = 0
            sc = _indent(nested[0]) if nested else 0
            while k < len(nested):
                if _indent(nested[k]) == sc and nested[k].strip().startswith("matrix:"):
                    k += 1 + len(_children(nested, k, sc))
                    continue
                out.append(nested[k])
                k += 1
            i += 1 + len(nested)
            continue
        out.append(ln)
        i += 1
    return out


def release_relevant_workflow(text: str) -> list[str] | None:
    """release.yml as an image sees it: the top-level `env:` block and the image build job, without comments or
    blank lines and re-indented canonically (see `canonical_lines`). None when either cannot be found, or the
    text cannot be read to the end: the workflow changed shape, and "cannot tell" is a build."""
    lines = canonical_lines(text)
    if lines is None:
        return None
    env: list[str] | None = None
    job: list[str] | None = None
    jobs_at = next((i for i, ln in enumerate(lines) if ln == "jobs:"), None)
    for i, line in enumerate(lines):
        if line == "env:":
            env = _children(lines, i, 0)
    if jobs_at is not None:
        jobs = _children(lines, jobs_at, 0)
        if jobs:
            job_indent = _indent(jobs[0])
            for k, ln in enumerate(jobs):
                if ln.strip() == f"{BUILD_JOB}:" and _indent(ln) == job_indent:
                    job = _children(jobs, k, job_indent)
    if not env or not job:
        return None
    # WHICH images the job builds (`needs`, `if`, the matrix) is the plan's decision, not a way of building one;
    # HOW each image is built is everything else in the job, plus the catalogue's name -> Dockerfile -> tier
    # table, read from wherever the workflow keeps it (the matrix before the plan, `IMAGE_CATALOGUE` after).
    job = drop_image_selection(job)
    table = sorted(set(CATALOG_RE.findall("\n".join(lines))))
    if not table:
        return None
    return env + [f"--- {BUILD_JOB} ---"] + job + ["--- catalogue ---"] + [" | ".join(row) for row in table]


def release_relevant(changed: list[str], base_sha: str, target: str, root: Path, show_fn=None) -> list[str]:
    """`changed` without the paths whose change provably cannot reach an image (see the notes at RELEASE_WIDE)."""
    show = show_fn or git_show
    judges = {
        "Cargo.toml": release_relevant_cargo,
        RELEASE_REL: release_relevant_workflow,
    }
    kept: list[str] = []
    for path in changed:
        judge = judges.get(path)
        if judge is not None:
            before, after = show(base_sha, path, root), show(target, path, root)
            if before is not None and after is not None:
                a, b = judge(before), judge(after)
                if a is not None and b is not None and a == b:
                    continue
        kept.append(path)
    return kept


# ── the plan ─────────────────────────────────────────────────────────────────
def baseline_tags(
    ref: str, names: list[str], keys: dict[str, str], root: Path, show_fn=None
) -> dict[str, str] | None:
    """The tag each image runs in production at `ref` (pin, else global.imageTag); None when unreadable."""
    show = show_fn or git_show
    prod = show(ref, PRODUCTION_REL, root)
    base = global_image_tag(prod)
    if base is None:
        return None
    try:
        pins = parse_pins(show(ref, PINS_REL, root), keys)
    except PlanError:
        return None
    return {n: pins.get(n, base) for n in names}


def release_published(repo: str, tag: str, get) -> bool:
    """True when a GitHub Release exists for `tag`.

    A bootstrap promotion creates the final tag and images but skips `publish-release`; its deployment
    record is a success without a deploy. The release is the durable marker of a verified promotion.
    """
    try:
        get(f"/repos/{repo}/releases/tags/{tag}")
    except Exception as e:  # noqa: BLE001 - only a 404 means "not published"
        if "HTTP 404" in str(e):
            return False
        raise
    return True


def production_succeeded_tags(
    repo: str,
    get=None,
    *,
    sha_fn=tag_sha,
    tags_at=final_tags_at,
    release_exists=None,
    root: Path = ROOT,
) -> set[str]:
    """Final tags whose NEWEST GitHub `production` deployment ended in success.

    A final git tag only TRIGGERS promotion: promote.yml creates the registry tags in its re-tag job and
    publishes the release only after production verified, and a failed promotion leaves its tag in place.
    So the tag proves nothing about the image. The deployment history is the record promote-guard already
    trusts (pipeline.py), read the same way: one deployment per run of the production job, whose status is
    the job's result.

    A normal promotion now runs on the rc ref, so its deployment record names `vX.Y.Z-rcN`. The final tag
    is created at the same commit, and `publish-release` runs only after the deploy verified. Map a
    successful rc record to the final tag(s) at that commit and require the release; a `bootstrap` run
    (tag + images, no deploy, no release) never becomes a baseline. Legacy final-ref deployments still count.

    `get` is injected by tests; by default it is pipeline.github_get.
    """
    if get is None:
        get = _load("pipeline_for_release", "deploy/pipeline.py").github_get
    if release_exists is None:
        release_exists = lambda tag: release_published(repo, tag, get)  # noqa: E731
    deployments = get(f"/repos/{repo}/deployments?environment=production&per_page=100")
    succeeded: set[str] = set()
    seen: set[str] = set()
    for dep in deployments:  # newest first
        ref = str(dep.get("ref", "")).replace("refs/tags/", "")
        if ref in seen or not (FINAL_TAG_RE.match(ref) or RC_TAG_RE.match(ref)):
            continue
        seen.add(ref)
        statuses = get(f"/repos/{repo}/deployments/{dep['id']}/statuses?per_page=1")
        if not statuses or statuses[0].get("state") != "success":
            continue
        if FINAL_TAG_RE.match(ref):
            succeeded.add(ref)
            continue
        sha = sha_fn(ref, root)
        if sha is None:
            continue
        for final in tags_at(sha, root):
            if release_exists(final):
                succeeded.add(final)
    return succeeded


def reachable_final_tags(target: str, root: Path) -> list[str]:
    out = git("tag", "--merged", target, "--sort=-v:refname", root=root, check=False)
    return [t for t in out.split() if FINAL_TAG_RE.match(t)]


def latest_final_tag(
    target: str,
    exclude: str | None,
    root: Path,
    verified=None,
    tags_fn=reachable_final_tags,
) -> str | None:
    """The newest reachable final tag that was PROMOTED SUCCESSFULLY (`verified(tag)` is true).

    `verified=None` means "cannot tell": no baseline, so everything is built. A newer final tag whose
    promotion failed is skipped, not trusted.
    """
    if verified is None:
        return None
    for tag in tags_fn(target, root):
        if tag != exclude and verified(tag):
            return tag
    return None


def make_plan(
    root: Path,
    *,
    baseline_ref: str | None,
    target: str = "HEAD",
    diff_fn=diff_names,
    sha_fn=tag_sha,
    show_fn=None,
    exists_fn=None,
) -> dict:
    cat = catalogue(root)
    names = [c["name"] for c in cat]
    keys = chart_keys(root)
    missing = [n for n in names if n not in keys]
    if missing:
        raise PlanError(f"chart has no values key for image(s) {missing}")
    cfg = ci_scope.load_config(root)
    graph = ci_scope.load_workspace(root)
    inputs = dockerfile_inputs(root, cat)

    images: dict[str, dict] = {}
    tags = baseline_tags(baseline_ref, names, keys, root, show_fn) if baseline_ref else None
    reason_all = None
    if baseline_ref is None:
        reason_all = "no baseline release: building everything"
    elif tags is None:
        reason_all = f"baseline {baseline_ref} has no readable production values: building everything"

    cache: dict[str, dict[str, str]] = {}
    for name in names:
        if reason_all:
            images[name] = {"build": True, "reason": reason_all, "reuse_tag": None}
            continue
        tag = tags[name]  # type: ignore[index]
        sha = sha_fn(tag, root) if FINAL_TAG_RE.match(tag) else None
        if sha is None:
            images[name] = {"build": True, "reason": f"baseline tag {tag} is not a final git tag: building", "reuse_tag": None}
            continue
        if sha not in cache:
            changed = release_relevant(diff_fn(sha, target, root), sha, target, root, show_fn)
            cache[sha] = images_for_paths(changed, root, cat, cfg=cfg, graph=graph, inputs=inputs)
        hit = cache[sha].get(name)
        if hit:
            images[name] = {"build": True, "reason": hit, "reuse_tag": None}
        elif exists_fn is not None and not exists_fn(name, tag):
            images[name] = {"build": True, "reason": f"baseline image {name}:{tag} is not in the registry: building", "reuse_tag": None}
        else:
            images[name] = {"build": False, "reason": f"unchanged since {tag}", "reuse_tag": tag}

    affected = [n for n in names if images[n]["build"]]
    reuse = {n: images[n]["reuse_tag"] for n in names if not images[n]["build"]}
    return {
        "baseline": baseline_ref,
        "target": target,
        "images": images,
        "affected": affected,
        "reuse": reuse,
        "catalogue": cat,
    }


# ── outputs ──────────────────────────────────────────────────────────────────
def github_lines(plan: dict) -> list[str]:
    by_name = {c["name"]: c for c in plan["catalogue"]}
    matrix = {"image": [by_name[n] for n in plan["affected"]]}
    return [
        f"affected={json.dumps(plan['affected'])}",
        f"matrix={json.dumps(matrix)}",
        f"any={'true' if plan['affected'] else 'false'}",
        f"backend={'true' if any(n.startswith('layanan-') for n in plan['affected']) else 'false'}",
        f"frontend={'true' if any(n.startswith('antarmuka-') for n in plan['affected']) else 'false'}",
        f"reuse={json.dumps(plan['reuse'])}",
        f"baseline={plan['baseline'] or ''}",
    ]


def summary(plan: dict) -> str:
    rows = ["| Image | Action | Why |", "|---|---|---|"]
    for name, info in plan["images"].items():
        action = "build" if info["build"] else f"reuse `{info['reuse_tag']}`"
        rows.append(f"| {name} | {action} | {info['reason']} |")
    note = plan.get("baseline_note", "")
    return f"Release plan against baseline `{plan['baseline'] or 'none'}` ({note})\n\n" + "\n".join(rows) + "\n"


REGISTRY_ABSENT = re.compile(r"no such manifest|manifest unknown|not found|name unknown", re.I)


OWNER_RE = re.compile(r"^[A-Za-z0-9](?:[A-Za-z0-9-]{0,38})$")


def owner_of(repo: str) -> str:
    """The registry owner of `owner/name`. An empty or malformed owner is an ERROR, never a broken reference."""
    owner = repo.split("/", 1)[0] if "/" in repo else ""
    if not OWNER_RE.match(owner):
        raise Unverifiable(f"cannot derive a registry owner from the repository {repo!r}: expected owner/name")
    return owner


def registry_has(owner: str, name: str, tag: str, run=subprocess.run) -> bool:
    """True when the image is in the registry, False when the registry says it is not.

    The OWNER IS AN ARGUMENT, found once from the repository (`discover_repo`): this function reads no
    environment of its own, so it can never probe a reference built from a different or empty owner.
    Anything other than a clear "found" or "not there" (no docker, no login, a timeout, a denied pull) is an
    ERROR: "I could not look" must never read as "the image is missing".
    """
    if not OWNER_RE.match(owner or ""):
        raise Unverifiable(f"invalid registry owner {owner!r}: refusing to build an image reference from it")
    image = f"ghcr.io/{owner}/simpelv2-{name}:{tag}"
    try:
        done = run(["docker", "manifest", "inspect", image], capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as e:
        raise Unverifiable(f"cannot query the registry for {image}: {e}. Install docker and run `docker login ghcr.io`.") from e
    if done.returncode == 0:
        return True
    if REGISTRY_ABSENT.search(done.stderr or ""):
        return False
    raise Unverifiable(
        f"cannot query the registry for {image}: {(done.stderr or '').strip()[-200:]} "
        "Run `docker login ghcr.io` with a token that has read:packages."
    )


def registry_probe(owner: str, run=subprocess.run):
    """The `exists_fn(name, tag)` make_plan expects, bound to ONE owner."""
    owner_of(f"{owner}/x")  # validates now, not at the first image
    return lambda name, tag: registry_has(owner, name, tag, run)


GITHUB_REMOTE = re.compile(r"github\.com[:/]([A-Za-z0-9._-]+/[A-Za-z0-9._-]+?)(?:\.git)?/?$")


def discover_repo(explicit: str | None, env=None, run=subprocess.run) -> str | None:
    """owner/name from --repo, GITHUB_REPOSITORY, the origin remote, then `gh repo view`."""
    env = os.environ if env is None else env
    if explicit:
        return explicit
    if env.get("GITHUB_REPOSITORY"):
        return env["GITHUB_REPOSITORY"]
    try:
        url = run(["git", "remote", "get-url", "origin"], cwd=ROOT, capture_output=True, text=True, timeout=15).stdout.strip()
        m = GITHUB_REMOTE.search(url)
        if m:
            return m.group(1)
    except (OSError, subprocess.TimeoutExpired):
        pass
    try:
        done = run(["gh", "repo", "view", "--json", "nameWithOwner", "-q", ".nameWithOwner"], cwd=ROOT,
                   capture_output=True, text=True, timeout=30)
        if done.returncode == 0 and "/" in done.stdout.strip():
            return done.stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        pass
    return None


def discover_token(env=None, run=subprocess.run) -> str | None:
    """GITHUB_TOKEN, GH_TOKEN, then `gh auth token`. Never printed."""
    env = os.environ if env is None else env
    token = env.get("GITHUB_TOKEN") or env.get("GH_TOKEN")
    if token:
        return token
    try:
        done = run(["gh", "auth", "token"], capture_output=True, text=True, timeout=15)
        if done.returncode == 0 and done.stdout.strip():
            return done.stdout.strip()
    except (OSError, subprocess.TimeoutExpired):
        pass
    return None


def require_repo(explicit: str | None, env=None, run=subprocess.run) -> str:
    """The repository, found ONCE per command (flag, GITHUB_REPOSITORY, origin, gh); no repository is an error."""
    repo = discover_repo(explicit, env, run)
    if not repo:
        raise Unverifiable(
            "cannot tell which GitHub repository this is: pass --repo owner/name, set GITHUB_REPOSITORY, or run "
            "inside a clone whose origin is on GitHub"
        )
    owner_of(repo)  # a repository whose owner cannot name a registry is refused here, once
    return repo


def resolve_baseline(
    a,
    repo: str | None,
    root: Path = ROOT,
    get=None,
    env=None,
    run=subprocess.run,
    *,
    forced_baseline: str | None = None,
    ancestor_fn=is_ancestor,
) -> tuple[str | None, str]:
    """(baseline tag, note).

    The tag is a final tag that was promoted successfully and is reachable from `a.target`; None means the
    deployment record WAS read and holds no such tag (build everything, on purpose). When the record cannot be
    read at all this RAISES Unverifiable. `forced_baseline` is the baseline recorded in the pins file; it is
    validated, never replaced by a newer release.
    """
    env = os.environ if env is None else env
    if getattr(a, "no_verify", False):
        verified = lambda tag: True  # noqa: E731
        how = "unverified (--no-verify)"
    else:
        if not repo:
            raise Unverifiable("no repository to read the production deployments from")
        if get is None:
            token = discover_token(env, run)
            if not token:
                raise Unverifiable(
                    "no GitHub token to read the production deployments: set GITHUB_TOKEN, or run `gh auth login`"
                )
            env_token = env if env is not os.environ else os.environ
            env_token["GITHUB_TOKEN"] = token  # read by pipeline.github_get; never printed
        try:
            ok = production_succeeded_tags(repo, get)
        except Exception as e:  # noqa: BLE001 - not being able to read the record is not "no baseline"
            raise Unverifiable(f"cannot read the production deployments of {repo}: {e}") from e
        verified = ok.__contains__
        how = f"verified against the production deployments of {repo}"
    requested = forced_baseline if forced_baseline is not None else getattr(a, "baseline", None)
    if requested:
        if not FINAL_TAG_RE.match(requested):
            return None, f"{requested} is not a final tag: building everything"
        if getattr(a, "exclude_tag", None) == requested:
            return None, f"{requested} is the tag being released: building everything"
        if not ancestor_fn(requested, a.target, root):
            return None, f"{requested} is not reachable from {a.target}: building everything"
        if verified(requested):
            return requested, how
        return None, f"{requested} has no successful production deployment: building everything"
    tag = latest_final_tag(a.target, a.exclude_tag, root, verified=verified)
    if tag is None:
        return None, "no reachable final tag has a successful production deployment: building everything"
    return tag, how


def committed_pins(root: Path) -> dict[str, str]:
    p = root / PINS_REL
    return parse_pins(p.read_text(encoding="utf-8") if p.exists() else None, chart_keys(root))


def committed_baseline(root: Path) -> str | None:
    p = root / PINS_REL
    return parse_baseline(p.read_text(encoding="utf-8") if p.exists() else None)


def build_plan(a, run=subprocess.run, env=None, get=None, **plan_fns) -> dict:
    """plan/pins/check share this: the repository is found ONCE, and its owner reaches the baseline
    verification and the registry probe as an explicit value (no second reading of the environment)."""
    verify_images = a.cmd in ("pins", "check") or getattr(a, "check_images", False)
    needs_repo = verify_images or not getattr(a, "no_verify", False)
    repo = require_repo(getattr(a, "repo", None), env, run) if needs_repo else None
    # `check`/`plan` and `pins --keep-baseline` read the baseline recorded in the pins file. A production
    # release published while the bump PR is open must not move the plan under a green check; only
    # `Prepare Release` (pins --write without --keep-baseline) chooses a new baseline.
    prefer_recorded = a.cmd == "check" or getattr(a, "keep_baseline", False) or (
        a.cmd == "plan" and not getattr(a, "baseline", None)
    )
    recorded = committed_baseline(ROOT) if prefer_recorded else None
    baseline, note = resolve_baseline(
        a, repo, ROOT, get=get, env=env, run=run, forced_baseline=recorded
    )
    if recorded and baseline is None:
        raise PlanError(f"{PINS_REL}: recorded baseline {recorded} is not usable: {note}")
    if recorded:
        note = f"recorded baseline {recorded}; {note}"
    print(f"release-plan: baseline {baseline or 'none'}: {note}", file=sys.stderr)
    exists_fn = registry_probe(owner_of(repo), run) if verify_images else None  # type: ignore[arg-type]
    plan = make_plan(ROOT, baseline_ref=baseline, target=a.target, exists_fn=exists_fn, **plan_fns)
    plan["baseline_note"] = note
    return plan


def main(argv: list[str] | None = None, run=subprocess.run) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)

    def common(p: argparse.ArgumentParser) -> None:
        p.add_argument("--baseline", help="final tag the release is measured against (default: the latest final tag before --target)")
        p.add_argument("--target", default="HEAD")
        p.add_argument("--exclude-tag", help="never use this tag as the baseline (the version being released)")
        p.add_argument("--repo", help="owner/name whose production deployments verify the baseline (default: GITHUB_REPOSITORY, the origin remote, gh)")

    p_plan = sub.add_parser("plan")
    common(p_plan)
    p_plan.add_argument("--no-verify", action="store_true", help="exploration only: trust the git tag without the deployment record (pins and check never accept this)")
    p_plan.add_argument("--check-images", action="store_true", help="also require each baseline image to exist in the registry (pins and check always do)")
    p_plan.add_argument("--github", action="store_true", help="write outputs for GitHub Actions")
    p_plan.add_argument("--json", action="store_true")
    p_pins = sub.add_parser("pins")
    common(p_pins)
    p_pins.add_argument("--write", action="store_true")
    p_pins.add_argument(
        "--keep-baseline",
        action="store_true",
        help="reuse the baseline recorded in the pins file instead of choosing a newer release",
    )
    p_check = sub.add_parser("check")
    common(p_check)
    p_prom = sub.add_parser("promoted")
    p_prom.add_argument("--github", action="store_true")
    sub.add_parser("list")
    a = ap.parse_args(argv)

    try:
        if a.cmd == "list":
            print("\n".join(c["name"] for c in catalogue()))
            return 0
        if a.cmd == "promoted":
            names = [c["name"] for c in catalogue()]
            pinned = committed_pins(ROOT)
            unknown = sorted(set(pinned) - set(names))
            if unknown:
                raise PlanError(f"pins name image(s) the catalogue does not have: {unknown}")
            todo = [n for n in names if n not in pinned]
            if a.github:
                print(f"images={json.dumps(todo)}")
                print(f"any={'true' if todo else 'false'}")
            else:
                print("\n".join(todo))
            return 0

        # pins and check are verified end to end, here and in the release workflow alike: the deployment
        # record AND the registry. Only `plan` may be asked to skip either, for exploration.
        plan = build_plan(a, run=run)
        baseline = plan["baseline"]
        keys = chart_keys(ROOT)
        if a.cmd == "plan":
            if a.github:
                out = os.environ.get("GITHUB_OUTPUT")
                lines = github_lines(plan)
                if out:
                    with open(out, "a", encoding="utf-8") as fh:
                        fh.write("\n".join(lines) + "\n")
                step = os.environ.get("GITHUB_STEP_SUMMARY")
                if step:
                    with open(step, "a", encoding="utf-8") as fh:
                        fh.write(summary(plan))
                print("\n".join(lines))
            elif a.json:
                print(json.dumps({k: v for k, v in plan.items() if k != "catalogue"}, indent=2))
            else:
                print(summary(plan))
            return 0
        text = render_pins(plan["reuse"], keys, baseline)
        if a.cmd == "pins":
            if a.write:
                (ROOT / PINS_REL).write_text(text, encoding="utf-8")
                print(f"wrote {PINS_REL}")
            else:
                print(text, end="")
            return 0
        if a.cmd == "check":
            have = committed_pins(ROOT)
            if have != plan["reuse"]:
                print(f"::error file={PINS_REL}::the committed pins do not match the release plan against {baseline}")
                print(f"  committed: {json.dumps(have, sort_keys=True)}")
                print(f"  plan:      {json.dumps(plan['reuse'], sort_keys=True)}")
                print("  Regenerate the pins file from VERIFIED inputs, then commit it in the bump PR. Either:")
                print("    - locally, after `gh auth login` (repo access) and `docker login ghcr.io` (read:packages):")
                print("        python3 infra/scripts/release-plan.py pins --write")
                print("    - or click `Prepare Release`; it runs `pins --write` and `check` before opening the bump PR.")
                print("    - or let `auto-update-release-bump.yml` refresh it after main moves.")
                print("  A local run without credentials FAILS instead of writing an empty file; if it ever writes one,")
                print("  it was told there is no promoted baseline, and the workflow will say so too.")
                return 1
            print(f"release-plan: the pins match the plan against {baseline} ({len(plan['reuse'])} reused, {len(plan['affected'])} built)")
            return 0
    except PlanError as e:
        print(f"::error::release-plan: {e}")
        return 1
    return 2


if __name__ == "__main__":
    sys.exit(main())
