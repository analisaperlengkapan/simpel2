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
    ".github/actions/setup-rust/**",
    ".github/workflows/release.yml",
    "infra/scripts/release-plan.py",
]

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


class PlanError(Exception):
    pass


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


def render_pins(reuse: dict[str, str], keys: dict[str, str]) -> str:
    head = (
        "# Generated by infra/scripts/release-plan.py. Do not edit by hand.\n"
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


def production_succeeded_tags(repo: str, get=None) -> set[str]:
    """Final tags whose NEWEST GitHub `production` deployment ended in success.

    A final git tag only TRIGGERS promotion: promote.yml creates the registry tags in its re-tag job and
    publishes the release only after production verified, and a failed promotion leaves its tag in place.
    So the tag proves nothing about the image. The deployment history is the record promote-guard already
    trusts (pipeline.py), read the same way: one deployment per run of the production job, whose status is
    the job's result. `get` is injected by tests; by default it is pipeline.github_get.
    """
    if get is None:
        get = _load("pipeline_for_release", "deploy/pipeline.py").github_get
    deployments = get(f"/repos/{repo}/deployments?environment=production&per_page=100")
    succeeded: set[str] = set()
    seen: set[str] = set()
    for dep in deployments:  # newest first
        ref = str(dep.get("ref", "")).replace("refs/tags/", "")
        if not FINAL_TAG_RE.match(ref) or ref in seen:
            continue
        seen.add(ref)
        statuses = get(f"/repos/{repo}/deployments/{dep['id']}/statuses?per_page=1")
        if statuses and statuses[0].get("state") == "success":
            succeeded.add(ref)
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
            changed = diff_fn(sha, target, root)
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


def registry_has(name: str, tag: str) -> bool:
    """True when `docker manifest inspect` finds the image. Any doubt (no docker, no login) is False."""
    owner = os.environ.get("GITHUB_REPOSITORY_OWNER") or os.environ.get("GITHUB_REPOSITORY", "/").split("/")[0]
    image = f"ghcr.io/{owner}/simpelv2-{name}:{tag}"
    try:
        done = subprocess.run(["docker", "manifest", "inspect", image], capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired):
        return False
    return done.returncode == 0


def resolve_baseline(a, root: Path = ROOT, get=None) -> tuple[str | None, str]:
    """(baseline tag, note). The tag is a final tag that was promoted successfully, or None (build everything)."""
    if a.no_verify:
        verified = lambda tag: True  # noqa: E731
        how = "unverified (--no-verify)"
    else:
        repo = os.environ.get("GITHUB_REPOSITORY")
        if not repo:
            return None, "GITHUB_REPOSITORY is not set: cannot verify production deployments, building everything"
        try:
            ok = production_succeeded_tags(repo, get)
        except Exception as e:  # noqa: BLE001 - any failure to read the record means "cannot tell"
            return None, f"cannot read the production deployments ({e}): building everything"
        verified = ok.__contains__
        how = "verified against the GitHub production deployments"
    if a.baseline:
        if verified(a.baseline):
            return a.baseline, how
        return None, f"{a.baseline} has no successful production deployment: building everything"
    tag = latest_final_tag(a.target, a.exclude_tag, root, verified=verified)
    if tag is None:
        return None, "no reachable final tag has a successful production deployment: building everything"
    return tag, how


def committed_pins(root: Path) -> dict[str, str]:
    p = root / PINS_REL
    return parse_pins(p.read_text(encoding="utf-8") if p.exists() else None, chart_keys(root))


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)

    def common(p: argparse.ArgumentParser) -> None:
        p.add_argument("--baseline", help="final tag the release is measured against (default: the latest final tag before --target)")
        p.add_argument("--target", default="HEAD")
        p.add_argument("--exclude-tag", help="never use this tag as the baseline (the version being released)")
        p.add_argument("--no-verify", action="store_true", help="LOCAL USE ONLY: trust the git tag without the production deployment record")
        p.add_argument("--check-images", action="store_true", help="also require each baseline image to exist in the registry")

    p_plan = sub.add_parser("plan")
    common(p_plan)
    p_plan.add_argument("--github", action="store_true", help="write outputs for GitHub Actions")
    p_plan.add_argument("--json", action="store_true")
    p_pins = sub.add_parser("pins")
    common(p_pins)
    p_pins.add_argument("--write", action="store_true")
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

        baseline, note = resolve_baseline(a)
        print(f"release-plan: baseline {baseline or 'none'}: {note}", file=sys.stderr)
        plan = make_plan(
            ROOT, baseline_ref=baseline, target=a.target,
            exists_fn=registry_has if a.check_images else None,
        )
        plan["baseline_note"] = note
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
        text = render_pins(plan["reuse"], keys)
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
                print("  Regenerate with: python3 infra/scripts/release-plan.py pins --write")
                return 1
            print(f"release-plan: the pins match the plan against {baseline} ({len(plan['reuse'])} reused, {len(plan['affected'])} built)")
            return 0
    except PlanError as e:
        print(f"::error::release-plan: {e}")
        return 1
    return 2


if __name__ == "__main__":
    sys.exit(main())
