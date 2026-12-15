#!/usr/bin/env python3
"""Keep the cheap CI Cargo profiles honest, and keep them out of anything deployed.

WHY THIS EXISTS
---------------
The root Cargo.toml defines two profiles that exist only to make CI cheap:

  ci    `cargo test` in CI (dev minus everything that costs compile time)
  e2e   the binaries/images the Playwright suites run against, and the PR build gate

Both compile at opt-level 0, which is 3-4x faster than release (measured:
750 s -> 181 s for layanan-perlengkapan). That is only safe while three things
stay true, and none of them fails a build when it breaks:

  1. The crates whose RUNTIME cost matters (password hashing, other primitives,
     document/photo codecs) stay optimised in BOTH profiles. At opt-level 0 an
     argon2 hash takes tens of times longer and every e2e login times out, so a
     list that drifted between the two profiles, or that names a crate Cargo.lock
     no longer has (cargo only warns), silently brings that back.
  2. `ci` resets the `profile.dev.package.*` overrides it inherits (tokio/axum/
     leptos came out opt-level 3 with one codegen unit before it did).
  3. `e2e` keeps release's behaviour-changing settings (panic = "abort",
     overflow-checks off, no debug-assertions), so the images the suites run on
     behave like the ones that ship — and nothing deployed uses either profile:
     every Dockerfile defaults to `release`, and release.yml never mentions them.

  4. CI is cheap on EVERY trigger but the nightly schedule. A profile choice that
     keys on `pull_request` alone leaves the push to main, which runs far more often
     than the schedule, paying full release prices; and a `cargo test` or `cargo build`
     written without `--profile` quietly uses the dev profile (opt-level 1, dependencies
     at opt-level 2) or release. Only release.yml and promote.yml, which build what is
     deployed, are exempt.

Stdlib only on purpose: the ARC runner image ships no PyYAML.
"""

from __future__ import annotations

import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CHEAP = ("ci", "e2e")


def hot_crates(profile: dict) -> set[str]:
    """Packages the profile keeps optimised (opt-level above 0, not the `*` entry)."""
    return {
        name
        for name, cfg in profile.get("package", {}).items()
        if name != "*" and cfg.get("opt-level", 0) not in (0, "0")
    }


CANONICAL_PROFILE = "${{ github.event_name == 'schedule' && 'release' || 'e2e' }}"
PROFILE_KEY_RE = re.compile(r"^\s*(?:BUILD_PROFILE|E2E_CARGO_PROFILE):\s*(.+?)\s*$")
BUILD_ARG_RE = re.compile(r"^\s*CARGO_PROFILE=(.+?)\s*$")


def ci_trigger_problems(ci_yml: str) -> list[str]:
    """Promise 4: ci.yml picks the cheap profile on every trigger but the schedule."""
    problems: list[str] = []
    lines = [ln for ln in ci_yml.splitlines() if not ln.lstrip().startswith("#")]
    seen = 0
    for ln in lines:
        m = PROFILE_KEY_RE.match(ln) or BUILD_ARG_RE.match(ln)
        if not m:
            continue
        seen += 1
        if m.group(1) != CANONICAL_PROFILE:
            problems.append(
                f"ci.yml: profile choice `{m.group(1)}` must be exactly `{CANONICAL_PROFILE}` "
                "(cheap on every trigger, release only on the nightly schedule)"
            )
    if not seen:
        problems.append("ci.yml: no BUILD_PROFILE / E2E_CARGO_PROFILE / CARGO_PROFILE selection found")
    for i, ln in enumerate(lines):
        stripped = ln.strip()
        if stripped.startswith("- name:") or stripped.startswith("name:"):
            continue
        if re.search(r"\bcargo (test|build)\b", ln) and "--profile" not in ln and "--release" not in ln:
            problems.append(f"ci.yml: `{stripped[:90]}` has no --profile: it would use the default dev profile")
        if re.search(r"\bcargo (test|build)\b[^\n]*--release", ln):
            problems.append(f"ci.yml: `{stripped[:90]}` hard-codes --release")
        if re.search(r"\btrunk build --release\b(?!=)", ln):
            guard = "\n".join(lines[max(0, i - 2):i])
            if 'BUILD_PROFILE" = "release"' not in guard:
                problems.append(f"ci.yml: `{stripped[:90]}` is not behind the release-only branch")
    return problems


def check(manifest: dict, lock_text: str, dockerfiles: dict[str, str], release_yml: str, ci_yml: str = "") -> list[str]:
    problems: list[str] = ci_trigger_problems(ci_yml) if ci_yml else []
    profiles = manifest.get("profile", {})

    for name in CHEAP:
        if name not in profiles:
            problems.append(f"Cargo.toml: profile `{name}` is missing")
    if problems:
        return problems

    ci, e2e, dev = profiles["ci"], profiles["e2e"], profiles.get("dev", {})

    # 1. the optimised-crate lists agree, and every name is a real package
    ci_hot, e2e_hot = hot_crates(ci), hot_crates(e2e)
    if ci_hot != e2e_hot:
        diff = sorted(ci_hot ^ e2e_hot)
        problems.append(
            "Cargo.toml: the optimised crates of `ci` and `e2e` differ: "
            + ", ".join(diff)
            + " (keep the two lists equal)"
        )
    locked = set(re.findall(r'^name = "([^"]+)"', lock_text, re.M))
    for name in sorted((ci_hot | e2e_hot) - locked):
        problems.append(
            f"Cargo.toml: `{name}` is kept optimised but is not in Cargo.lock "
            "(cargo only warns; the crate would silently compile at opt-level 0)"
        )
    if not ({"argon2", "bcrypt"} <= ci_hot):
        problems.append("Cargo.toml: argon2 and bcrypt must stay optimised in `ci` and `e2e`")

    # 2. ci resets every dev package override it would otherwise inherit
    for name, cfg in dev.get("package", {}).items():
        if name == "*":
            continue
        reset = ci.get("package", {}).get(name)
        if reset is None or reset.get("opt-level", None) not in (0, "0"):
            problems.append(
                f"Cargo.toml: profile.dev.package.{name} is inherited by `ci`; "
                f"add profile.ci.package.{name} with opt-level = 0"
            )

    # 3. e2e behaves like release
    if e2e.get("inherits") != "release":
        problems.append('Cargo.toml: profile `e2e` must inherit "release"')
    for key, bad in (("panic", "unwind"), ("overflow-checks", True), ("debug-assertions", True)):
        if e2e.get(key) == bad:
            problems.append(f"Cargo.toml: profile `e2e` sets {key} = {bad!r}; release does not")
    if ci.get("inherits") != "dev":
        problems.append('Cargo.toml: profile `ci` must inherit "dev"')
    for key in ("overflow-checks", "debug-assertions"):
        if ci.get(key) is False:
            problems.append(f"Cargo.toml: profile `ci` turns {key} off; tests should keep it on")

    # 4. nothing deployed uses the cheap profiles
    for path, text in sorted(dockerfiles.items()):
        # A comment may quote the old command while explaining history.
        text = "\n".join(l for l in text.splitlines() if not l.lstrip().startswith("#"))
        if not re.search(r"^ARG CARGO_PROFILE=release$", text, re.M):
            problems.append(f"{path}: must declare `ARG CARGO_PROFILE=release` (the default is what ships)")
        if re.search(r"cargo (build|chef cook)[^\n]*--release", text):
            problems.append(f"{path}: build with `--profile ${{CARGO_PROFILE}}`, not a hard-coded --release")
    for name in CHEAP:
        if re.search(rf"--profile[ =]{name}\b|CARGO_PROFILE[:= ]+{name}\b", release_yml):
            problems.append(f".github/workflows/release.yml: must not build with the `{name}` profile")
    return problems


def main() -> int:
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text())
    lock_text = (ROOT / "Cargo.lock").read_text()
    dockerfiles = {
        str(p.relative_to(ROOT)): p.read_text()
        for p in sorted(ROOT.glob("layanan/*/Dockerfile")) + sorted(ROOT.glob("antarmuka/*/Dockerfile"))
        if re.search(r"cargo (build|chef cook)|trunk build", p.read_text())
    }
    release_yml = (ROOT / ".github/workflows/release.yml").read_text()
    ci_yml = (ROOT / ".github/workflows/ci.yml").read_text()

    problems = check(manifest, lock_text, dockerfiles, release_yml, ci_yml)

    # Self-test: the guard must catch the regressions it exists for.
    good_lock = lock_text
    base = {"profile": {"dev": {"package": {"tokio": {"opt-level": 3}}},
                        "ci": {"inherits": "dev", "package": {"*": {"opt-level": 0}, "tokio": {"opt-level": 0},
                                                              "argon2": {"opt-level": 2}, "bcrypt": {"opt-level": 2}}},
                        "e2e": {"inherits": "release", "package": {"*": {"opt-level": 0},
                                                                   "argon2": {"opt-level": 2}, "bcrypt": {"opt-level": 2}}}}}
    docker_ok = {"x/Dockerfile": "ARG CARGO_PROFILE=release\nRUN cargo build --profile ${CARGO_PROFILE}\n"}
    cases = {
        "a consistent set passes": (base, docker_ok, "", False),
        "lists that drift apart": ({**base, "profile": {**base["profile"], "e2e": {**base["profile"]["e2e"], "package": {"*": {"opt-level": 0}, "argon2": {"opt-level": 2}}}}}, docker_ok, "", True),
        "a dev override ci does not reset": ({**base, "profile": {**base["profile"], "dev": {"package": {"tokio": {"opt-level": 3}, "axum": {"opt-level": 3}}}}}, docker_ok, "", True),
        "a hard-coded --release in a Dockerfile": (base, {"x/Dockerfile": "ARG CARGO_PROFILE=release\nRUN cargo build --release\n"}, "", True),
        "a Dockerfile without the release default": (base, {"x/Dockerfile": "RUN cargo build --profile ${CARGO_PROFILE}\n"}, "", True),
        "release.yml building the cheap profile": (base, docker_ok, "run: cargo build --profile e2e", True),
    }
    ci_ok = (
        "          BUILD_PROFILE: " + CANONICAL_PROFILE + "\n"
        '        run: cargo build --profile "$BUILD_PROFILE" -p x\n'
        "        run: cargo test --profile ci -p x\n"
        '          if [ "$BUILD_PROFILE" = "release" ]; then\n'
        "            trunk build --release\n"
    )
    ci_cases = {
        "ci.yml with every command on a profile": (ci_ok, False),
        "a profile choice keyed on pull_request alone": (ci_ok.replace(CANONICAL_PROFILE, "${{ github.event_name == 'pull_request' && 'e2e' || 'release' }}"), True),
        "a cargo test without --profile": (ci_ok + "        run: cargo test -p y --lib\n", True),
        "a cargo build with --release hard-coded": (ci_ok + "        run: cargo build --release -p y\n", True),
        "a trunk build --release outside the release branch": (ci_ok + "        run: echo a\n        run: echo b\n        run: trunk build --release\n", True),
    }
    for label, (text, should_fail) in ci_cases.items():
        got = bool(ci_trigger_problems(text))
        if got != should_fail:
            print(f"::error::check-ci-profiles self-test FAILED: {label} (expected {'a problem' if should_fail else 'no problem'})")
            return 1
        print(f"  ok   {label}")
    for label, (m, d, r, should_fail) in cases.items():
        got = bool(check(m, good_lock, d, r))
        if got != should_fail:
            print(f"::error::check-ci-profiles self-test FAILED: {label} (expected {'a problem' if should_fail else 'no problem'})")
            return 1
        print(f"  ok   {label}")

    if problems:
        for p in problems:
            print(f"::error file=Cargo.toml::{p}")
        return 1
    print(f"check-ci-profiles: `ci` and `e2e` keep {len(hot_crates(manifest['profile']['ci']))} crates optimised, "
          f"reset the dev overrides, behave like release, and no deployed image uses them")
    return 0


if __name__ == "__main__":
    sys.exit(main())
