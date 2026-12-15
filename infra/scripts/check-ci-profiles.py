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


def check(manifest: dict, lock_text: str, dockerfiles: dict[str, str], release_yml: str) -> list[str]:
    problems: list[str] = []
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

    problems = check(manifest, lock_text, dockerfiles, release_yml)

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
