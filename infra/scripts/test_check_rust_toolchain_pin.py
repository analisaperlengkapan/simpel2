#!/usr/bin/env python3
"""Tests for check-rust-toolchain-pin.py (the guard) and use-baked-toolchain.sh (the step).

Run: python3 infra/scripts/test_check_rust_toolchain_pin.py

Part 1 mutates the real Dockerfile / action / workflows and expects the guard to notice.
Part 2 runs the real shell step against a fake "baked" tree whose rustup/rustc/cargo are
stubs, so every branch (used, and each reason to fall back) is exercised without a
network and without a real toolchain.
"""
from __future__ import annotations

import importlib.util
import json
import os
import stat
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("pin_guard", HERE / "check-rust-toolchain-pin.py")
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)

DOCKERFILE = guard.DOCKERFILE.read_text(encoding="utf-8")
ACTION = guard.ACTION.read_text(encoding="utf-8")
SCRIPT_TEXT = guard.SCRIPT.read_text(encoding="utf-8")
WORKFLOWS = guard.load_workflows()
SCOPE = json.loads(guard.SCOPE.read_text(encoding="utf-8"))


def run_guard(dockerfile=DOCKERFILE, action=ACTION, script=SCRIPT_TEXT, workflows=None, scope=None):
    return guard.check(dockerfile, action, script, WORKFLOWS if workflows is None else workflows, SCOPE if scope is None else scope)


class GuardOnTheRealRepo(unittest.TestCase):
    def test_repo_is_consistent(self):
        problems, _ = run_guard()
        self.assertEqual(problems, [])

    def test_parsers_see_the_real_values(self):
        args = guard.dockerfile_args(DOCKERFILE)
        self.assertEqual(args["RUST_TOOLCHAIN"], guard.action_default(ACTION, "toolchain"))
        self.assertEqual(guard.action_default(ACTION, "baked-toolchain"), "true")
        uses = [u for text in WORKFLOWS.values() for u in guard.setup_rust_uses(text)]
        self.assertGreaterEqual(len(uses), 10, "the parser must find the real setup-rust call sites")
        self.assertTrue(any(w.get("components") for _, w in uses))
        self.assertTrue(any(w.get("targets") == "wasm32-unknown-unknown" for _, w in uses))


class GuardCatchesMistakes(unittest.TestCase):
    def assertCaught(self, needle, **kw):
        problems, _ = run_guard(**kw)
        self.assertTrue(any(needle in p for p in problems), f"expected a problem mentioning {needle!r}, got {problems}")

    def test_image_and_action_versions_drift(self):
        self.assertCaught("bakes", dockerfile=DOCKERFILE.replace("ARG RUST_TOOLCHAIN=1.97.1", "ARG RUST_TOOLCHAIN=1.98.0", 1))

    def test_action_default_bumped_alone(self):
        self.assertCaught("bakes", action=ACTION.replace("default: '1.97.1'", "default: '1.98.0'", 1))

    def test_component_used_by_ci_missing_from_image(self):
        self.assertCaught("rustfmt", dockerfile=DOCKERFILE.replace('ARG RUST_COMPONENTS="clippy rustfmt"', 'ARG RUST_COMPONENTS="clippy"', 1))

    def test_target_used_by_ci_missing_from_image(self):
        self.assertCaught("wasm32-unknown-unknown", dockerfile=DOCKERFILE.replace('ARG RUST_TARGETS="wasm32-unknown-unknown"', 'ARG RUST_TARGETS=""', 1))

    # release.yml compiles inside the Dockerfiles and has no setup-rust job today, so these cases add one
    # (the way a future job would) instead of mutating a call site that no longer exists.
    RELEASE_JOB = (
        "jobs:\n  x:\n    steps:\n      - uses: ./.github/actions/setup-rust\n        with:\n"
        "          targets: wasm32-unknown-unknown\n{flag}"
    )

    def test_release_workflow_takes_the_toolchain_from_the_image(self):
        text = self.RELEASE_JOB.format(flag="")
        self.assertCaught("must install its own toolchain", workflows={**WORKFLOWS, "release.yml": text})

    def test_release_workflow_flag_set_to_true(self):
        text = self.RELEASE_JOB.format(flag="          baked-toolchain: 'true'\n")
        self.assertCaught("must install its own toolchain", workflows={**WORKFLOWS, "release.yml": text})

    def test_release_workflow_flag_set_to_false_is_accepted(self):
        text = self.RELEASE_JOB.format(flag="          baked-toolchain: 'false'\n")
        problems, _ = run_guard(workflows={**WORKFLOWS, "release.yml": text})
        self.assertEqual(problems, [])

    def test_promote_workflow_would_be_covered_too(self):
        added = "jobs:\n  x:\n    steps:\n      - uses: ./.github/actions/setup-rust\n        with:\n          targets: wasm32-unknown-unknown\n"
        self.assertCaught("must install its own toolchain", workflows={**WORKFLOWS, "promote.yml": added})

    def test_install_step_loses_its_condition(self):
        mutated = ACTION.replace(
            "    - name: Install Rust toolchain\n      if: steps.baked.outputs.used != 'true'\n",
            "    - name: Install Rust toolchain\n", 1)
        self.assertNotEqual(mutated, ACTION)
        self.assertCaught("Install Rust toolchain", action=mutated)

    def test_rustup_bootstrap_step_loses_its_condition(self):
        name = "Ensure rustup binary is available (self-hosted resilience)"
        mutated = ACTION.replace(f"    - name: {name}\n      if: steps.baked.outputs.used != 'true'\n", f"    - name: {name}\n", 1)
        self.assertNotEqual(mutated, ACTION)
        self.assertCaught("Ensure rustup", action=mutated)

    def test_baked_toolchain_default_turned_off(self):
        mutated = ACTION.replace("    default: 'true'\n  cache-key:", "    default: 'false'\n  cache-key:", 1)
        self.assertNotEqual(mutated, ACTION)
        self.assertCaught("must default to 'true'", action=mutated)

    def test_other_pinned_toolchain_is_a_notice_not_an_error(self):
        text = "jobs:\n  x:\n    steps:\n      - uses: ./.github/actions/setup-rust\n        with:\n          toolchain: '1.50.0'\n          components: miri\n"
        problems, notices = run_guard(workflows={"ci.yml": text})
        self.assertEqual(problems, [])
        self.assertTrue(any("1.50.0" in n for n in notices))

    def test_the_matrix_targets_are_read_from_ci_scope_json(self):
        self.assertIn("wasm32-unknown-unknown", guard.scope_targets(SCOPE))

    def test_matrix_target_missing_from_image(self):
        self.assertCaught("aarch64-unknown-linux-gnu", scope={"units": [{"targets": "aarch64-unknown-linux-gnu"}]})

    def test_expression_targets_are_skipped_not_failed(self):
        text = "jobs:\n  x:\n    steps:\n      - uses: ./.github/actions/setup-rust\n        with:\n          targets: ${{ matrix.targets || '' }}\n"
        problems, notices = run_guard(workflows={"ci.yml": text})
        self.assertEqual(problems, [])
        self.assertTrue(any("expression" in n for n in notices))


STUB_RUSTUP = """#!/usr/bin/env bash
# Stand-in for the rustup proxy: also answers as rustc / cargo (argv0).
name="$(basename "$0")"
tc="${FAKE_TOOLCHAIN_VERSION:-1.97.1}"
case "$name" in
  rustc)
    [ "${FAKE_RUSTC_BROKEN:-}" = 1 ] && exit 127
    if [ "$1" = "-vV" ]; then echo "rustc $tc"; echo "host: x86_64-unknown-linux-gnu"; exit 0; fi
    echo "rustc $tc (abcdef 2026-01-01)"; exit 0;;
  cargo) echo "cargo $tc"; exit 0;;
esac
case "$1 $2" in
  "default "*) [ -n "$FAKE_DEFAULT_LOG" ] && echo "$2" >> "$FAKE_DEFAULT_LOG"; exit 0;;
  "component list") printf '%s\\n' cargo-x86_64-unknown-linux-gnu clippy-x86_64-unknown-linux-gnu rustfmt-x86_64-unknown-linux-gnu rustc-x86_64-unknown-linux-gnu rust-std-x86_64-unknown-linux-gnu rust-std-wasm32-unknown-unknown; exit 0;;
  "target list") printf '%s\\n' x86_64-unknown-linux-gnu wasm32-unknown-unknown; exit 0;;
esac
exit 0
"""


def make_baked(root: Path, version="1.97.1", manifest=True) -> Path:
    baked = root / "baked"
    (baked / "cargo" / "bin").mkdir(parents=True)
    (baked / "rustup" / "toolchains" / f"{version}-x86_64-unknown-linux-gnu" / "lib").mkdir(parents=True)
    (baked / "rustup" / "toolchains" / f"{version}-x86_64-unknown-linux-gnu" / "lib" / "marker").write_text("x")
    rustup = baked / "cargo" / "bin" / "rustup"
    rustup.write_text(STUB_RUSTUP)
    rustup.chmod(rustup.stat().st_mode | stat.S_IXUSR)
    for proxy in ("rustc", "cargo"):
        os.symlink("rustup", baked / "cargo" / "bin" / proxy)
    if manifest:
        (baked / "MANIFEST").write_text(f"toolchain={version}\ncomponents=clippy rustfmt\ntargets=wasm32-unknown-unknown\n")
    return baked


class BakedToolchainStep(unittest.TestCase):
    def run_step(self, tmp: Path, baked: Path, *, toolchain="1.97.1", targets="", components="", env_extra=None):
        job = tmp / "job"
        (job / "cargo" / "bin").mkdir(parents=True)
        (job / "rustup").mkdir(parents=True)
        (job / "cargo" / "bin" / "stale").write_text("left over from a previous job")
        out, genv = tmp / "output", tmp / "env"
        out.write_text("")
        genv.write_text("")
        env = {
            **os.environ,
            "SIMPEL_BAKED_RUST_HOME": str(baked),
            "TOOLCHAIN": toolchain, "TARGETS": targets, "COMPONENTS": components,
            "CARGO_HOME": str(job / "cargo"), "RUSTUP_HOME": str(job / "rustup"),
            "GITHUB_OUTPUT": str(out), "GITHUB_ENV": str(genv),
            "FAKE_DEFAULT_LOG": str(tmp / "default.log"),
        }
        env.pop("CARGO_INCREMENTAL", None)
        env.pop("CARGO_TERM_COLOR", None)
        env.update(env_extra or {})
        proc = subprocess.run(["bash", str(guard.SCRIPT)], env=env, capture_output=True, text=True, timeout=60)
        return proc, out.read_text(), genv.read_text(), job

    def test_uses_the_baked_toolchain(self):
        with tempfile.TemporaryDirectory() as t:
            tmp = Path(t)
            proc, out, genv, job = self.run_step(tmp, make_baked(tmp), targets="wasm32-unknown-unknown", components="rustfmt, clippy")
            self.assertEqual(proc.returncode, 0, proc.stderr)
            self.assertIn("used=true", out)
            self.assertIn("CARGO_INCREMENTAL=0", genv)
            self.assertIn("CARGO_TERM_COLOR=always", genv)
            self.assertTrue((job / "rustup" / "toolchains" / "1.97.1-x86_64-unknown-linux-gnu" / "lib" / "marker").exists())
            self.assertTrue((job / "cargo" / "bin" / "rustc").is_symlink(), "proxy links must stay links")
            self.assertFalse((job / "cargo" / "bin" / "stale").exists(), "the job's Rust home starts clean")
            self.assertEqual((tmp / "default.log").read_text().split(), ["1.97.1"])

    def test_the_copy_is_private_and_writable(self):
        with tempfile.TemporaryDirectory() as t:
            tmp = Path(t)
            baked = make_baked(tmp)
            proc, out, _, job = self.run_step(tmp, baked)
            self.assertIn("used=true", out, proc.stderr)
            marker = job / "rustup" / "toolchains" / "1.97.1-x86_64-unknown-linux-gnu" / "lib" / "marker"
            marker.write_text("changed by the job")
            original = baked / "rustup" / "toolchains" / "1.97.1-x86_64-unknown-linux-gnu" / "lib" / "marker"
            self.assertEqual(original.read_text(), "x", "a job must never be able to change the shared tree")

    def test_preset_cargo_env_is_not_overridden(self):
        with tempfile.TemporaryDirectory() as t:
            tmp = Path(t)
            _, out, genv, _ = self.run_step(tmp, make_baked(tmp), env_extra={"CARGO_INCREMENTAL": "1", "CARGO_TERM_COLOR": "never"})
            self.assertIn("used=true", out)
            self.assertNotIn("CARGO_INCREMENTAL", genv)
            self.assertNotIn("CARGO_TERM_COLOR", genv)

    def assertFellBack(self, tmp, proc, out, job, reason):
        self.assertEqual(proc.returncode, 0, "falling back must never fail the job: " + proc.stderr)
        self.assertIn("used=false", out)
        self.assertNotIn("used=true", out)
        self.assertIn(reason, proc.stdout)
        self.assertTrue((job / "cargo" / "bin").is_dir() and (job / "rustup").is_dir(), "fallback leaves the empty private homes")
        self.assertEqual(list((job / "cargo" / "bin").iterdir()), [], "fallback wipes everything it copied")
        self.assertEqual(list((job / "rustup").iterdir()), [])

    def test_falls_back_without_a_baked_toolchain(self):
        with tempfile.TemporaryDirectory() as t:
            tmp = Path(t)
            proc, out, _, job = self.run_step(tmp, tmp / "does-not-exist")
            self.assertFellBack(tmp, proc, out, job, "no ")

    def test_falls_back_without_a_manifest(self):
        with tempfile.TemporaryDirectory() as t:
            tmp = Path(t)
            proc, out, _, job = self.run_step(tmp, make_baked(tmp, manifest=False))
            self.assertFellBack(tmp, proc, out, job, "MANIFEST")

    def test_falls_back_on_another_version(self):
        with tempfile.TemporaryDirectory() as t:
            tmp = Path(t)
            proc, out, _, job = self.run_step(tmp, make_baked(tmp), toolchain="1.95.0")
            self.assertFellBack(tmp, proc, out, job, "image has 1.97.1, job wants 1.95.0")

    def test_falls_back_on_a_component_the_image_lacks(self):
        with tempfile.TemporaryDirectory() as t:
            tmp = Path(t)
            proc, out, _, job = self.run_step(tmp, make_baked(tmp), components="clippy, miri")
            self.assertFellBack(tmp, proc, out, job, "component miri")

    def test_falls_back_on_a_target_the_image_lacks(self):
        with tempfile.TemporaryDirectory() as t:
            tmp = Path(t)
            proc, out, _, job = self.run_step(tmp, make_baked(tmp), targets="wasm32-unknown-unknown aarch64-unknown-linux-gnu")
            self.assertFellBack(tmp, proc, out, job, "target aarch64-unknown-linux-gnu")

    def test_falls_back_when_rustc_does_not_run(self):
        with tempfile.TemporaryDirectory() as t:
            tmp = Path(t)
            proc, out, _, job = self.run_step(tmp, make_baked(tmp), env_extra={"FAKE_RUSTC_BROKEN": "1"})
            self.assertFellBack(tmp, proc, out, job, "rustc does not run")

    def test_falls_back_when_rustc_reports_another_version(self):
        with tempfile.TemporaryDirectory() as t:
            tmp = Path(t)
            proc, out, _, job = self.run_step(tmp, make_baked(tmp), env_extra={"FAKE_TOOLCHAIN_VERSION": "1.96.0"})
            self.assertFellBack(tmp, proc, out, job, "rustc reports 1.96.0")


if __name__ == "__main__":
    unittest.main(verbosity=2)
