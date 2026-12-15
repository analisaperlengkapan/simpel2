#!/usr/bin/env python3
"""Guard the release composition: the pins file, and what Helm renders from it.

WHY THIS EXISTS
---------------
A selective release (release-plan.py) rebuilds only the images a change can alter and pins the others to the
tag they already run (`infra/helm/simpel/values-release-pins.yaml`). That file is the one place where
"staging and production run the same images" is decided, so it must not be wrong in quiet ways:

  * a pin that names an image the chart does not have is ignored by Helm, and the image silently follows
    global.imageTag to a tag that was never built;
  * a pin to a tag that is not a final release (an rc, a typo, a branch name) deploys something production
    never promoted;
  * a pin newer than what production runs would deploy a version nobody released;
  * staging and production values that no longer describe the same release (rc of one version, final of
    another) make the promotion re-tag the wrong images.

CHECKS (all offline; `--render` also needs `helm`)
--------------------------------------------------
  1. the pins file parses strictly and every pin names a catalogue image;
  2. every pinned tag is a final `vX.Y.Z`, and it exists as a git tag when tags are available;
  3. every pinned tag is OLDER than global.imageTag of production (a pin is "what already runs");
  4. staging's rc and production's final tag are the same version (`vX.Y.Z-rcN` / `vX.Y.Z`);
  5. every `helm upgrade|install|template|lint|diff` of the release chart with an environment profile
     (values-staging/production) passes the pins file RIGHT AFTER the profile and before any secrets or
     override (workflows, deploy.sh, the RUNBOOK, the README and the skills): a manual deploy that skips
     it asks Helm for a new tag of an image the release did not build;
  6. --render: `helm template` with the pins renders the pinned images at their pins and every other image
     at global.imageTag, and differs from the render without pins in nothing else; the same render through
     `infra/helm/deploy.sh` uses the overlay.

STDLIB ONLY: the ARC runner image ships neither PyYAML nor yq.
"""
from __future__ import annotations

import importlib.util
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CHART = ROOT / "infra" / "helm" / "simpel"


def _load(name: str, filename: str):
    spec = importlib.util.spec_from_file_location(name, ROOT / "infra" / "scripts" / filename)
    mod = importlib.util.module_from_spec(spec)
    sys.modules[name] = mod
    spec.loader.exec_module(mod)  # type: ignore[union-attr]
    return mod


rp = _load("release_plan_for_manifest", "release-plan.py")
FINAL = re.compile(r"^v(\d+)\.(\d+)\.(\d+)$")
RC = re.compile(r"^v(\d+)\.(\d+)\.(\d+)-rc(\d+)$")


def version_key(tag: str) -> tuple[int, int, int] | None:
    m = FINAL.match(tag)
    return (int(m.group(1)), int(m.group(2)), int(m.group(3))) if m else None


def check(
    pins_text: str | None,
    staging_text: str,
    production_text: str,
    names: list[str],
    keys: dict[str, str],
    tag_exists=None,
) -> list[str]:
    problems: list[str] = []
    try:
        pins = rp.parse_pins(pins_text, keys)
    except rp.PlanError as e:
        return [str(e)]

    for name in pins:
        if name not in names:
            problems.append(f"pin for `{name}`: not an image the release builds")

    staging = rp.global_image_tag(staging_text)
    production = rp.global_image_tag(production_text)
    if staging is None or production is None:
        problems.append("global.imageTag is missing from values-staging.yaml or values-production.yaml")
        return problems

    rc = RC.match(staging)
    prod_key = version_key(production)
    if not rc:
        problems.append(f"values-staging.yaml records global.imageTag={staging!r}, not a `vX.Y.Z-rcN` tag")
    if prod_key is None:
        problems.append(f"values-production.yaml records global.imageTag={production!r}, not a final `vX.Y.Z` tag")
    if rc and prod_key and tuple(int(x) for x in rc.groups()[:3]) != prod_key:
        problems.append(
            f"staging runs the rc of v{'.'.join(rc.groups()[:3])} but production's tag is {production}: "
            "the two values files must describe the same release (they change in one bump PR)"
        )

    for name, tag in sorted(pins.items()):
        key = version_key(tag)
        if key is None:
            problems.append(f"pin `{name}: {tag}` is not a final `vX.Y.Z` tag (an rc or a branch is never what production runs)")
            continue
        if prod_key and key >= prod_key:
            problems.append(f"pin `{name}: {tag}` is not older than production's {production}: a pin is what already runs")
        if tag_exists is not None and not tag_exists(tag):
            problems.append(f"pin `{name}: {tag}` has no such git tag")
    return problems


# ── every Helm call of the release chart carries the pins ───────────────────
PINS_NAME = "values-release-pins.yaml"
HELM_VERB = re.compile(r"\bhelm\s+(?:upgrade|install|template|lint|diff)\b")
PROFILE_PATH = re.compile(r"values-(?:staging|production|<\w+>|\$\{?\w+\}?)\.yaml")
VALUES_ARG = re.compile(r"(?:^|\s)(?:-f|--values)(?:\s+|=)(\"[^\"]*\"|'[^']*'|\S+)")
RELEASE_CHART = re.compile(r"infra/helm/simpel\b|<chart>/simpel\b|\$CHART_DIR|\$\{?chart\}?\b|\"?\$c\"?\s")


def logical_lines(text: str, window: bool = False) -> list[tuple[int, str]]:
    """Physical lines joined across a trailing backslash: (first line number, the whole command).

    `window=True` (Markdown) also joins the next few lines of the same paragraph: a command quoted in prose
    wraps without a backslash.
    """
    if window:
        lines = text.splitlines()
        res: list[tuple[int, str]] = []
        for i, raw in enumerate(lines):
            if not HELM_VERB.search(raw):
                continue
            parts = [raw.rstrip().rstrip("\\")]
            for nxt in lines[i + 1 : i + 5]:
                if not nxt.strip() or HELM_VERB.search(nxt) or nxt.lstrip().startswith("```"):
                    break
                parts.append(nxt.strip().rstrip("\\"))
            res.append((i + 1, " ".join(parts)))
        return res
    out: list[tuple[int, str]] = []
    buf, start = "", 0
    for n, raw in enumerate(text.splitlines(), 1):
        line = raw.rstrip()
        if not buf:
            start = n
        if line.endswith("\\"):
            buf += line[:-1] + " "
            continue
        out.append((start, buf + line))
        buf = ""
    if buf:
        out.append((start, buf))
    return out


def helm_call_problems(text: str, where: str) -> list[str]:
    """Calls of the release chart with an environment profile whose NEXT values file is not the pins file."""
    problems = []
    for n, cmd in logical_lines(text, window=where.endswith(".md")):
        if not HELM_VERB.search(cmd) or not RELEASE_CHART.search(cmd + " "):
            continue
        files = [m.group(1).strip("\"'`,;") for m in VALUES_ARG.finditer(cmd)]
        profile = next((i for i, f in enumerate(files) if PROFILE_PATH.search(f)), None)
        if profile is None:
            continue
        nxt = files[profile + 1] if profile + 1 < len(files) else ""
        if not nxt.endswith(PINS_NAME):
            problems.append(
                f"{where}:{n}: a helm call with {files[profile]} must pass `-f .../{PINS_NAME}` right after it "
                f"(before any secrets or override); the next values file is {nxt or 'none'}"
            )
    return problems


def deploy_script_problems(text: str, where: str = "infra/helm/deploy.sh") -> list[str]:
    """deploy.sh builds its values arguments once: the pins follow the profile for staging and production
    (a review environment is not a release and keeps no pins), and no helm call may bypass that array."""
    problems = []
    if not re.search(r"VALUES_ARGS\+=\(-f \"\$PINS_FILE\"\)", text) or PINS_NAME not in text:
        problems.append(f"{where}: no VALUES_ARGS entry adds {PINS_NAME} after the environment profile")
    for n, cmd in logical_lines(text):
        if re.search(r"\bhelm\s+(?:upgrade|template|diff)\b", cmd) and not cmd.lstrip().startswith("#"):
            if "VALUES_ARGS[@]" not in cmd and "$VALUES_FILE" in cmd:
                problems.append(f"{where}:{n}: a helm call uses -f \"$VALUES_FILE\" directly and skips the pins; use \"${{VALUES_ARGS[@]}}\"")
    return problems


def helm_files() -> list[Path]:
    out: list[Path] = []
    out += sorted((ROOT / ".github" / "workflows").glob("*.yml"))
    out += sorted((ROOT / ".claude" / "skills").glob("**/*.md"))
    out += [ROOT / "infra" / "helm" / "RUNBOOK.md", ROOT / "infra" / "helm" / "README.md"]
    out += sorted((ROOT / "infra" / "scripts").glob("**/*.sh"))
    return [p for p in out if p.exists()]


def all_helm_call_problems() -> list[str]:
    problems: list[str] = []
    for path in helm_files():
        problems += helm_call_problems(path.read_text(encoding="utf-8"), str(path.relative_to(ROOT)))
    deploy = ROOT / "infra" / "helm" / "deploy.sh"
    problems += deploy_script_problems(deploy.read_text(encoding="utf-8"))
    return problems


def git_tag_exists(tag: str) -> bool | None:
    """None when this clone has no tags at all (a shallow checkout): the existence check then says nothing."""
    listing = subprocess.run(["git", "tag", "--list"], cwd=ROOT, capture_output=True, text=True)
    if listing.returncode != 0 or not listing.stdout.strip():
        return None
    return rp.tag_sha(tag, ROOT) is not None


def render(values: list[str], extra: list[str] | None = None) -> str:
    cmd = ["helm", "template", "simpel", str(CHART)]
    for f in values:
        cmd += ["-f", f]
    cmd += extra or []
    done = subprocess.run(cmd, capture_output=True, text=True)
    if done.returncode != 0:
        raise rp.PlanError(f"helm template failed: {done.stderr.strip()[-400:]}")
    return done.stdout


# A Secret value the chart generates on each render (a base64 blob) and the checksum annotations built from it.
RANDOM_LINE = re.compile(r"^(\s+[A-Za-z0-9_.-]+:\s+[A-Za-z0-9+/=]{40,}|\s+checksum/[A-Za-z0-9_.-]+:\s+\S+)\s*$", re.M)
IMAGE_LINE = re.compile(r"^\s*image:\s*\"?(ghcr\.io/[^\s\"]*simpelv2-[^\s\"]+)\"?\s*$", re.M)


def image_refs(text: str) -> list[str]:
    return IMAGE_LINE.findall(text)


def check_render(env: str, names: list[str]) -> list[str]:
    """`helm template` with and without the pins: only the pinned images may change, and to their pins."""
    problems: list[str] = []
    values = CHART / f"values-{env}.yaml"
    pins_file = CHART / "values-release-pins.yaml"
    if not shutil.which("helm"):
        return ["helm is not installed: cannot render"]
    tag = rp.global_image_tag(values.read_text(encoding="utf-8")) or ""
    keys = rp.chart_keys(ROOT)
    pins = rp.parse_pins(pins_file.read_text(encoding="utf-8") if pins_file.exists() else None, keys)

    try:
        plain = render([str(values)])
        pinned = render([str(values), str(pins_file)]) if pins_file.exists() else plain
    except rp.PlanError as e:
        return [str(e)]

    a, b = image_refs(plain), image_refs(pinned)
    if len(a) != len(b):
        return [f"{env}: the pins change the NUMBER of rendered images ({len(a)} -> {len(b)})"]
    pin_by_image = {f"simpelv2-{n}": t for n, t in pins.items()}
    for before, after in zip(a, b):
        base = before.rsplit("/", 1)[-1]
        name, _, was = base.partition(":")
        if name in pin_by_image:
            if not after.endswith(f":{pin_by_image[name]}"):
                problems.append(f"{env}: {name} renders as {after.rsplit('/', 1)[-1]}, not its pin {pin_by_image[name]}")
        elif before != after:
            problems.append(f"{env}: {name} is not pinned yet its image changed ({before.rsplit('/', 1)[-1]} -> {after.rsplit('/', 1)[-1]})")
        elif was != tag and name.removeprefix("simpelv2-") in names:
            problems.append(f"{env}: {name} renders at {was}, not global.imageTag {tag}")
    # The manual wrapper must compose the same thing: deploy.sh renders with the pins too.
    via = subprocess.run(
        ["bash", str(ROOT / "infra" / "helm" / "deploy.sh"), env, "template"],
        capture_output=True, text=True,
    )
    if via.returncode != 0:
        problems.append(f"{env}: deploy.sh template failed: {via.stderr.strip()[-300:]}")
    elif image_refs(via.stdout) != b:
        problems.append(f"{env}: deploy.sh renders different images than helm with the pins (the wrapper skips the overlay)")
    # Nothing else may differ: strip the image lines and what the chart makes up on every render (a
    # generated key or certificate in a Secret, the checksum annotations that follow them) and compare.
    strip = lambda t: RANDOM_LINE.sub("<random>", IMAGE_LINE.sub("image: <image>", t))  # noqa: E731
    if strip(plain) != strip(pinned):
        problems.append(f"{env}: the pins file changes something other than image references")
    return problems


def selftest() -> int:
    names = ["antarmuka-portal", "layanan-authenc"]
    keys = {"antarmuka-portal": "portal", "layanan-authenc": "authenc"}
    stag = "global:\n  imageTag: v0.1.7-rc1\n"
    prod = "global:\n  imageTag: v0.1.7\n"
    pins = lambda body: "# gen\n" + body  # noqa: E731
    exists = lambda tag: tag in {"v0.1.6", "v0.1.5"}  # noqa: E731
    failures = 0

    def expect(desc: str, got: list[str], needle: str | None) -> None:
        nonlocal failures
        ok = (not got) if needle is None else any(needle in p for p in got)
        print(f"  {'ok  ' if ok else 'FAIL'} {desc}")
        if not ok:
            failures += 1
            print(f"       got: {got}")

    good = pins("portal:\n  image:\n    tag: v0.1.6\n")
    expect("a valid release passes", check(good, stag, prod, names, keys, exists), None)
    expect("no pins file passes (full release)", check(None, stag, prod, names, keys, exists), None)
    expect("an empty pins mapping passes", check("{}\n", stag, prod, names, keys, exists), None)
    expect("a pin for an image the chart lacks is refused",
           check(pins("nonsense:\n  image:\n    tag: v0.1.6\n"), stag, prod, names, keys, exists), "not a chart image key")
    expect("a pin to an rc tag is refused",
           check(pins("portal:\n  image:\n    tag: v0.1.6-rc2\n"), stag, prod, names, keys, exists), "not a final")
    expect("a pin newer than production is refused",
           check(pins("portal:\n  image:\n    tag: v0.1.8\n"), stag, prod, names, keys, exists), "not older")
    expect("a pin equal to production's tag is refused",
           check(pins("portal:\n  image:\n    tag: v0.1.7\n"), stag, prod, names, keys, exists), "not older")
    expect("a pin to a tag that does not exist is refused",
           check(pins("portal:\n  image:\n    tag: v0.1.4\n"), stag, prod, names, keys, exists), "no such git tag")
    expect("staging and production on different versions are refused",
           check(good, "global:\n  imageTag: v0.1.8-rc1\n", prod, names, keys, exists), "same release")
    expect("a final tag in the staging file is refused",
           check(good, "global:\n  imageTag: v0.1.7\n", prod, names, keys, exists), "vX.Y.Z-rcN")
    expect("an rc tag in the production file is refused",
           check(good, stag, "global:\n  imageTag: v0.1.7-rc1\n", names, keys, exists), "final")
    expect("a stray line in the pins file is refused",
           check(pins("portal:\n  image:\n    tag: v0.1.6\n  replicas: 2\n"), stag, prod, names, keys, exists), "unexpected line")
    chart = "infra/helm/simpel"
    good_call = (
        f"helm upgrade --install simpel {chart} \\\n  -f {chart}/values-staging.yaml \\\n"
        f"  -f {chart}/{PINS_NAME} \\\n  -f ~/values-secrets.yaml --namespace simpelv2-staging\n"
    )
    expect("a helm call with the pins right after the profile passes", helm_call_problems(good_call, "x.md"), None)
    expect("a helm call without the pins is refused",
           helm_call_problems(good_call.replace(f"  -f {chart}/{PINS_NAME} \\\n", ""), "x.md"), "must pass")
    expect("the pins AFTER the secrets are refused",
           helm_call_problems(
               f"helm upgrade simpel {chart} -f {chart}/values-production.yaml -f ~/secrets.yaml -f {chart}/{PINS_NAME}\n", "x.sh"),
           "must pass")
    expect("the pins BEFORE the profile are refused",
           helm_call_problems(f"helm template simpel {chart} -f {chart}/{PINS_NAME} -f {chart}/values-staging.yaml\n", "x.sh"),
           "must pass")
    expect("helm lint without the pins is refused",
           helm_call_problems(f"helm lint {chart} -f {chart}/values-<env>.yaml\n", "x.md"), "must pass")
    expect("a command wrapped without a backslash in Markdown is still read",
           helm_call_problems(f"Run `helm upgrade simpel {chart} -f\n{chart}/values-staging.yaml -n ns`.\n", "x.md"), "must pass")
    expect("another chart with an environment profile is not this guard's business",
           helm_call_problems("helm lint infra/helm/metallb -f infra/helm/metallb/values-staging.yaml\n", "x.sh"), None)
    real_deploy = (ROOT / "infra" / "helm" / "deploy.sh").read_text(encoding="utf-8")
    expect("the real deploy.sh passes", deploy_script_problems(real_deploy), None)
    bypass_old = 'helm template "$RELEASE" "$CHART_DIR" ' + chr(92) + '\n      "${VALUES_ARGS[@]}"'
    bypass_new = 'helm template "$RELEASE" "$CHART_DIR" ' + chr(92) + '\n      -f "$VALUES_FILE"'
    expect("a helm call that bypasses VALUES_ARGS in deploy.sh is refused",
           deploy_script_problems(real_deploy.replace(bypass_old, bypass_new, 1)) if bypass_old in real_deploy else ["(mutation did not apply)"],
           "skips the pins")
    expect("deploy.sh without the pins entry is refused",
           deploy_script_problems(real_deploy.replace('VALUES_ARGS+=(-f "$PINS_FILE")', ':')), "no VALUES_ARGS entry")
    print("selftest:", "all detections hold" if not failures else f"{failures} FAILED")
    return 1 if failures else 0


def main(argv: list[str]) -> int:
    if "--selftest" in argv:
        return selftest()
    try:
        names = [c["name"] for c in rp.catalogue(ROOT)]
        keys = rp.chart_keys(ROOT)
        pins_path = CHART / "values-release-pins.yaml"
        exists = lambda tag: git_tag_exists(tag) is not False  # noqa: E731
        problems = check(
            pins_path.read_text(encoding="utf-8") if pins_path.exists() else None,
            (CHART / "values-staging.yaml").read_text(encoding="utf-8"),
            (CHART / "values-production.yaml").read_text(encoding="utf-8"),
            names, keys, exists,
        )
        problems += all_helm_call_problems()
        if "--render" in argv:
            for env in ("staging", "production"):
                problems += check_render(env, names)
    except rp.PlanError as e:
        problems = [str(e)]
    for p in problems:
        print(f"::error file=infra/helm/simpel/values-release-pins.yaml::{p}")
    if problems:
        return 1
    print("check-release-manifest: the pins, the staging rc and the production tag describe one release")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
